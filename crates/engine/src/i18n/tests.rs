use super::*;

fn catalog_bytes(entries: &[(&str, &str)], big_endian: bool) -> Vec<u8> {
    let word = |value: u32| if big_endian { value.to_be_bytes() } else { value.to_le_bytes() };
    let count = entries.len() as u32;
    let tables = 28;
    let mut strings = Vec::new();
    let mut original_table = Vec::new();
    let mut translation_table = Vec::new();
    let strings_start = tables + 16 * count;
    for (original, _) in entries {
        original_table.extend_from_slice(&word(original.len() as u32));
        original_table.extend_from_slice(&word(strings_start + strings.len() as u32));
        strings.extend_from_slice(original.as_bytes());
        strings.push(0);
    }
    for (_, translation) in entries {
        translation_table.extend_from_slice(&word(translation.len() as u32));
        translation_table.extend_from_slice(&word(strings_start + strings.len() as u32));
        strings.extend_from_slice(translation.as_bytes());
        strings.push(0);
    }
    let mut bytes = Vec::new();
    for value in [0x9504_12de, 0, count, tables, tables + 8 * count, 0, 0] {
        bytes.extend_from_slice(&word(value));
    }
    bytes.extend_from_slice(&original_table);
    bytes.extend_from_slice(&translation_table);
    bytes.extend_from_slice(&strings);
    bytes
}

const HEADER: &str = "Content-Type: text/plain; charset=UTF-8\nPlural-Forms: nplurals=2; plural=n != 1;\n";

fn built_catalog(big_endian: bool) -> MsgCatalog {
    let bytes = catalog_bytes(
        &[
            ("", HEADER),
            ("Open", "Öffnen"),
            ("Menu\u{4}Open", "Menü öffnen"),
            ("%d file\0%d files", "%d Datei\0%d Dateien"),
            ("Untranslated", ""),
        ],
        big_endian,
    );
    MsgCatalog::from_bytes(&bytes).expect("a well-formed catalogue loads")
}

#[test]
fn a_catalogue_of_either_byte_order_answers_a_message_a_context_key_and_a_plural() {
    for big_endian in [false, true] {
        let catalog = built_catalog(big_endian);
        assert_eq!(catalog.get("Open", None), Some("Öffnen"));
        assert_eq!(catalog.get("Open", Some("Menu")), Some("Menü öffnen"));
        assert_eq!(catalog.get("Open", Some("Other")), Some("Öffnen"));
        assert_eq!(catalog.get_plural("%d file", 1, None), Some("%d Datei"));
        assert_eq!(catalog.get_plural("%d file", 5, None), Some("%d Dateien"));
        assert_eq!(catalog.get("Untranslated", None), None);
        assert_eq!(catalog.get("Missing", None), None);
        assert_eq!(catalog.len(), 3);
    }
}

#[test]
fn a_damaged_catalogue_is_refused_with_its_cause() {
    assert_eq!(MsgCatalog::from_bytes(&[0; 8]).unwrap_err(), CatalogError::TooShort);
    assert_eq!(MsgCatalog::from_bytes(&[0; 40]).unwrap_err(), CatalogError::BadMagic);
    let mut bytes = catalog_bytes(&[("A", "B")], false);
    bytes[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(MsgCatalog::from_bytes(&bytes).unwrap_err(), CatalogError::OutOfRange { entry: 0 });
}

#[test]
fn the_plural_expressions_of_the_catalogues_of_kicad_pick_the_forms_of_their_languages() {
    let russian = PluralForms::parse(
        "nplurals=3; plural=n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2;",
    )
    .expect("the Russian header parses");
    let russian_forms: Vec<u32> = [1, 2, 5, 11, 21, 22, 25, 111].iter().map(|n| russian.index(*n)).collect();
    assert_eq!(russian_forms, [0, 1, 2, 2, 0, 1, 2, 2]);

    let arabic = PluralForms::parse(
        "nplurals=6; plural=n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5;",
    )
    .expect("the Arabic header parses");
    let arabic_forms: Vec<u32> = [0, 1, 2, 3, 10, 11, 99, 100, 101].iter().map(|n| arabic.index(*n)).collect();
    assert_eq!(arabic_forms, [0, 1, 2, 3, 3, 4, 4, 5, 5]);

    let japanese = PluralForms::parse("nplurals=1; plural=0;").expect("the Japanese header parses");
    assert_eq!([0, 1, 7].map(|n| japanese.index(n)), [0, 0, 0]);

    let english = PluralForms::parse("nplurals=2; plural=(n != 1);").expect("the English header parses");
    assert_eq!([0, 1, 2].map(|n| english.index(n)), [1, 0, 1]);
    assert_eq!(PluralForms::parse("nplurals=2; plural=n +;"), None);
}

#[test]
fn the_german_catalogue_of_the_install_translates_a_message_and_a_plural_and_the_context_falls_back() {
    let roots: Vec<_> = locale_data_path().into_iter().collect();
    assert!(!roots.is_empty(), "KICAD_CLI must point to an install that has share/kicad/internat");
    let mut translations = Translations::english();
    translations.set_language("Deutsch", &roots, None).expect("the German catalogue is installed");
    assert!(translations.is_loaded());
    assert_eq!(translations.gettext("Set Language"), "Sprache");
    assert_eq!(translations.gettext("Preferences"), "Einstellungen");
    assert_eq!(translations.pgettext("Menu", "Undo"), "Rückgängig");
    assert_eq!(translations.gettext("A message that KiCad does not have"), "A message that KiCad does not have");
    let singular = "%d WRL 3D model could not be matched to an equivalent STEP model.";
    let plural = "%d WRL 3D models could not be matched to equivalent STEP models.";
    assert_eq!(translations.ngettext(singular, plural, 1), "Das %d WRL-3D-Modell konnte keinem entsprechenden STEP-Modell zugeordnet werden.");
    assert!(translations.ngettext(singular, plural, 3).starts_with("Die %d WRL-3D-Modelle"));
}

#[test]
fn a_language_without_a_catalogue_reports_it_and_leaves_the_english_strings() {
    let mut translations = Translations::english();
    let error = translations.set_language("Deutsch", &[], None).unwrap_err();
    assert_eq!(error, SetLanguageError::NotInstalled);
    assert_eq!(error.to_string(), "The KiCad language file for this language is not installed.");
    assert_eq!(translations.gettext("Preferences"), "Preferences");
    assert_eq!(translations.language_label(), "Deutsch");
    assert!(translations.set_language("English", &[], None).is_ok());
    assert!(translations.set_language(DEFAULT_LABEL, &[], None).is_ok());
    assert_eq!(translations.language_label(), DEFAULT_LABEL);
}

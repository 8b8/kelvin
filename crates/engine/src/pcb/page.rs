// Port of KiCad 10.0.8 common/page_info.cpp and common/title_block.cpp, with their board-file parsers from pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr_parser.cpp.

use super::lexer::{Result, Tok};
use super::out::{quote, Out};
use super::parser::Parser;
use super::units::format_double2str;

const MIN_PAGE_SIZE_MM: f64 = 25.4;
const MAX_PAGE_SIZE_PCBNEW_MM: f64 = 48000.0 * 0.0254;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSizeType {
    A5,
    A4,
    A3,
    A2,
    A1,
    A0,
    A,
    B,
    C,
    D,
    E,
    Gerber,
    UsLetter,
    UsLegal,
    UsLedger,
    User,
}

const PAGE_SIZE_TYPES: [(PageSizeType, &str, f64, f64); 16] = [
    (PageSizeType::A5, "A5", 8268.0, 5827.0),
    (PageSizeType::A4, "A4", 11693.0, 8268.0),
    (PageSizeType::A3, "A3", 16535.0, 11693.0),
    (PageSizeType::A2, "A2", 23386.0, 16535.0),
    (PageSizeType::A1, "A1", 33110.0, 23386.0),
    (PageSizeType::A0, "A0", 46811.0, 33110.0),
    (PageSizeType::A, "A", 11000.0, 8500.0),
    (PageSizeType::B, "B", 17000.0, 11000.0),
    (PageSizeType::C, "C", 22000.0, 17000.0),
    (PageSizeType::D, "D", 34000.0, 22000.0),
    (PageSizeType::E, "E", 44000.0, 34000.0),
    (PageSizeType::Gerber, "GERBER", 32000.0, 32000.0),
    (PageSizeType::User, "User", 17000.0, 11000.0),
    (PageSizeType::UsLetter, "USLetter", 11000.0, 8500.0),
    (PageSizeType::UsLegal, "USLegal", 14000.0, 8500.0),
    (PageSizeType::UsLedger, "USLedger", 17000.0, 11000.0),
];

#[derive(Debug, Clone, PartialEq)]
pub struct PageInfo {
    pub page_type: PageSizeType,
    pub width_mils: f64,
    pub height_mils: f64,
    pub portrait: bool,
}

impl Default for PageInfo {
    fn default() -> PageInfo {
        PageInfo::of_type(PageSizeType::A4)
    }
}

impl PageInfo {
    pub fn of_type(page_type: PageSizeType) -> PageInfo {
        let (_, _, w, h) = PAGE_SIZE_TYPES.iter().find(|p| p.0 == page_type).copied().expect("every type is listed");
        PageInfo { page_type, width_mils: w, height_mils: h, portrait: h > w }
    }

    pub fn from_name(name: &str) -> Option<PageInfo> {
        PAGE_SIZE_TYPES.iter().find(|p| p.1.eq_ignore_ascii_case(name)).map(|p| PageInfo::of_type(p.0))
    }

    pub fn type_name(&self) -> &'static str {
        PAGE_SIZE_TYPES.iter().find(|p| p.0 == self.page_type).expect("every type is listed").1
    }

    fn update_portrait(&mut self) {
        self.portrait = self.height_mils > self.width_mils;
    }

    pub fn set_width_mils(&mut self, width: f64) {
        if self.width_mils != width {
            self.width_mils = width.max(10.0);
            self.page_type = PageSizeType::User;
            self.update_portrait();
        }
    }

    pub fn set_height_mils(&mut self, height: f64) {
        if self.height_mils != height {
            self.height_mils = height.max(10.0);
            self.page_type = PageSizeType::User;
            self.update_portrait();
        }
    }

    pub fn set_portrait(&mut self, portrait: bool) {
        if self.portrait != portrait {
            std::mem::swap(&mut self.width_mils, &mut self.height_mils);
            self.portrait = portrait;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TitleBlock {
    pub title: String,
    pub date: String,
    pub revision: String,
    pub company: String,
    pub comments: [String; 9],
}

impl Parser<'_> {
    pub fn parse_page_info(&mut self) -> Result<PageInfo> {
        self.lx.need_symbol()?;
        let mut page = PageInfo::from_name(self.lx.text())
            .ok_or_else(|| self.lx.error(format!("Page type '{}' is not valid.", self.lx.text())))?;
        if page.page_type == PageSizeType::User {
            let width = self.parse_double("width")?.clamp(MIN_PAGE_SIZE_MM, MAX_PAGE_SIZE_PCBNEW_MM);
            let height = self.parse_double("height")?.clamp(MIN_PAGE_SIZE_MM, MAX_PAGE_SIZE_PCBNEW_MM);
            page.set_width_mils(width * 1000.0 / 25.4);
            page.set_height_mils(height * 1000.0 / 25.4);
        }
        self.next()?;
        if self.is("portrait") {
            page.set_portrait(true);
            self.need_right()?;
        } else if self.lx.cur_tok() != Tok::Right {
            return Err(self.lx.expecting("portrait|)"));
        }
        Ok(page)
    }

    pub fn parse_title_block(&mut self) -> Result<TitleBlock> {
        let mut block = TitleBlock::default();
        while self.next_list()? {
            let slot = if self.is("title") {
                &mut block.title
            } else if self.is("date") {
                &mut block.date
            } else if self.is("rev") {
                &mut block.revision
            } else if self.is("company") {
                &mut block.company
            } else if self.is("comment") {
                let number = self.parse_int("comment")?;
                if !(1..=9).contains(&number) {
                    return Err(self.lx.error(format!("{number} is not a valid title block comment number")));
                }
                &mut block.comments[number as usize - 1]
            } else {
                return Err(self.lx.expecting("title, date, rev, company, or comment"));
            };
            self.lx.next_tok()?;
            *slot = self.lx.text().to_string();
            self.need_right()?;
        }
        Ok(block)
    }
}

impl Out<'_> {
    pub fn format_page_info(&mut self, page: &PageInfo) {
        self.print(&format!("(paper {}", quote(page.type_name())));
        if page.page_type == PageSizeType::User {
            self.print(&format!(
                " {} {}",
                format_double2str(page.width_mils * 25.4 / 1000.0),
                format_double2str(page.height_mils * 25.4 / 1000.0)
            ));
        } else if page.portrait {
            self.print(" portrait");
        }
        self.print(")");
    }

    pub fn format_title_block(&mut self, block: &TitleBlock) {
        let texts = [&block.title, &block.date, &block.revision, &block.company].into_iter().chain(block.comments.iter());
        if texts.clone().all(String::is_empty) {
            return;
        }
        self.print("(title_block");
        for (key, value) in [("title", &block.title), ("date", &block.date), ("rev", &block.revision), ("company", &block.company)] {
            if !value.is_empty() {
                self.print(&format!("({key} {})", quote(value)));
            }
        }
        for (index, comment) in block.comments.iter().enumerate() {
            if !comment.is_empty() {
                self.print(&format!("(comment {} {})", index + 1, quote(comment)));
            }
        }
        self.print(")");
    }
}

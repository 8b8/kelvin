import json, os, pathlib, subprocess, sys, time, zlib
here = pathlib.Path(__file__).parent
circuits = json.loads((here / "circuits.json").read_text())
out = pathlib.Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
kelvin = os.environ["CARGO_TARGET_DIR"] + "/debug/kelvin"
for name, spec in circuits.items():
    if len(sys.argv) > 2 and name not in sys.argv[2:]:
        continue
    d = out / name; d.mkdir(exist_ok=True)
    (d / f"{name}.kicad_pro").write_text('{"meta":{"version":3}}\n')
    (d / f"{name}.kicad_sch").write_text('(kicad_sch (version 20250114) (generator "eeschema") (generator_version "9.0") (uuid "%s-0000-4000-8000-000000000000") (paper "A4") (lib_symbols) (sheet_instances (path "/" (page "1"))) (embedded_fonts no))\n' % format(zlib.crc32(name.encode()), "08x"))
    code = "return kelvin.build(%s)" % json.dumps(spec)
    start = time.time()
    r = subprocess.run([kelvin, "do", str(d / f"{name}.kicad_pro"), code, "--save", "--level", "all"], capture_output=True, text=True)
    took = time.time() - start
    print(f"== {name} {r.returncode} {took:.1f}s")
    if r.returncode or "stay in rows" in r.stdout:
        print([line for line in r.stdout.splitlines() if "stay in rows" in line] or r.stdout[-1500:], r.stderr[-800:])
    subprocess.run([os.environ["KICAD_CLI"], "sch", "export", "svg", "-e", "-o", str(d), str(d / f"{name}.kicad_sch")], capture_output=True)
    subprocess.run(["rsvg-convert", "-w", "2400", "-b", "white", "-o", str(out / f"{name}.png"), str(d / f"{name}.svg")])

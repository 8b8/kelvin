pub(super) const START_LOCAL: &str = "Kelvin does a whole KiCad job in one call: do {path:\"board.kicad_pro\",code,save:true}. The code argument lists the script API with its columns, so write the full script at once: read, edit, write the files asked for, return what the answer needs. New project: create:true. Fab files: deliver:{folder:\"fab\"}. Project settings: do {path,setup,save:true}.";
pub(super) const START_ATTACHED: &str = "Kelvin edits the design open in the app: do {code,save:true}. The code argument lists the script API with its columns, so write the full script at once: read, edit, return what the answer needs.";
pub(super) const BODY: &str = r#"The reply to an edit carries the changes and the DRC, ERC and parity results: persisted:true with no worse rows means done. A failed script changes nothing and names the fix: correct it and send it again, never discard. Do not parse or write .kicad files or use pcbnew: that skips the checks.
Existing board, one line each: do {dsl:"decouple U1 caps=C1,C2; route all max=60; pour GND layers=F.Cu,B.Cu; stitch GND; check",save:true}. Library part: kelvin.lib.create({library:"Local",register:true,name,pins:[{number,type,at_mm,size_mm}]}). Anything else: search by task."#;

pub const SCRIPT: &str = r#"Body of a JS function run in Kelvin on the open design. mm and degrees. One script does the whole job; return only what you need to see.
READ, plain arrays to filter, map and count:
kelvin.parts("R*,C1" or {value:"10k"}): ref value footprint symbol fields dnp in_bom on_board in_pos x y rot side locked x1 y1 x2 y2
kelvin.find({kind,ref?,net?,layer?,near?,radius?}) by kind: track net layer width length x1 y1 x2 y2; via net drill size x y; hole drill length plated ref x y; pad ref pad(number) net x y w h drill shape side; net name class length pads vias unrouted; zone net layers priority; pin ref pin(number) name net type; text text layer x y size angle; shape layer shape x1 y1 x2 y2 cx cy d points, with ref:"D1" the part's own drawing, so the centre of its body circle; label; sheet
kelvin.summary(), diff("old.kicad_pcb","new.kicad_pcb" or a git revision), xray({power:{J1:12}}) for voltage drop, rules(), connections({net or ref}): {net,ends}, measure("U1.3","C1.1"): gap_mm, wiring("pins.csv" or {"U1.3":"SDA"},{fix:true}) compares every pin's net with a wanted list, moves the wrong ones and routes them again, wiring("board",{fix:true}) makes the schematic follow the board, drc() and erc(): errors warnings rules[{rule,severity,count,violations}]
EDIT parts by assignment, schematic and board change together: p.value="4k7"; p.fields.MPN="X"; p.footprint="Lib:Name"; p.symbol="Lib:Name"; p.dnp=true; p.x=12; p.rot=90; p.ref="R7". p.pins[1]="GND" rewires a pin, null frees it. Tracks follow. Or kelvin.patch({R1:{value:"4k7",fields:{MPN:"X"},pins:{1:"GND"}},C7:null}), null removes a part. A new symbol keeps each net on the pin of the same function. kelvin.rename({SDA:"I2C_SDA",R1:"R2",R2:"R1"}) renames nets and parts everywhere at once
BOARD kelvin.board.setOutline({rect:[x1,y1,x2,y2]} or {points} or {dxf:"case.dxf",layer:"EDGE",holes:"HOLES"}), board.holes({at_mm:[[x,y]],size:"M3"} or [{at_mm:[x,y],drill_mm:7.2},{at_mm:[x,y],slot_mm:[5,3]}]), layout.arrange({parts:["U1"] or "all"}) places parts, board.reroute({nets:["GND"]} or {all:true}) keeps track widths, board.tune({nets:["CLK","D0"],within_mm:0.2}) matches track lengths, board.pour({net,layers}), board.text({text:"REV B",near:"J1.1"}) finds a clean silkscreen spot, near is optional; a board text row from find takes t.x=12, t.y=8, t.text="REV C", and a part's label is find({kind:"field",ref:"R1"}).find(f=>f.on=="board"&&f.field=="Reference"), same writes
RULES kelvin.spacing([{name:"isolation",between:[["GND","+5V"],["HV*"]],mm:6.4}]) adds the design rule, measures the gap and names what breaks it; kelvin.setup({net_classes:{classes:[{name:"Power",track_mm:1}],patterns:[{pattern:"+12V",netclass:"Power"}]},constraints:{min_clearance_mm:0.15}})
FILES kelvin.write("answer.json",obj), write("list.csv",rows), read(path) also gives the text of a PDF, files(), bom({columns:["Reference","Value","Footprint","Quantity","MPN"],path:"bom.csv"}) leaves out DNP parts
VARIANTS kelvin.variants({Lite:{"M1,Q1":{dnp:true},R1:{value:"1k5",fields:{MPN:"X"}}}}), then bom({variant:"Lite",columns,path})
NEW BOARD, finished in this call with create, save and deliver: return kelvin.build({parts:{J1:"screw terminal 2",U1:"NE555 DIP-8",R1:"10k 0805",C1:"100nF 0603",D1:"red led 0805",Q1:{symbol:"Lib:Name",footprint:"Lib:Name",value:"X"}},nets:{VCC:["J1.1","U1.VCC"],GND:["J1.2","U1.1"]},rails:["VCC","GND"],board:{size_mm:[40,25],radius_mm:3,holes:{count:4,size:"M2.5",inset_mm:3.5},labels:[{text:"5V",near:"J1.1"}]},finish:{pour:{net:"GND",layers:["B.Cu"]}}}). It picks parts, wires, places with connectors at the edges, routes, pours and tidies. Only for a position the task gives, add board.anchors_mm:{J1:[105,112,90]}; the board's top left corner is at 100,100.
ADD PARTS to this design, placed and routed: kelvin.build({parts:{R9:"10k 0603"},nets:{EN:["R9.1","U1.3"],GND:["R9.2"]}}), pins of parts already there by name. sheet:"MOTOR A" beside parts puts them on that sheet (one part elsewhere: {sheet:"/"} in its object). When one sheet file is used several times, write the circuit once for one use: every use gets its own parts (R101, R201) and an object says where a net leaves each use: ISENSE:["R102.2","C103.1",{"MOTOR A":"J4.1","MOTOR B":"J4.2"}]
REPEAT a sheet or loose parts, numbered, wired, placed and routed like the original: kelvin.repeat("Valve",{Pump:{refs:200,pins:{DRIVE:"J1:5"},D101:{value:"SS54"}}}) or (["R1","C1"],7,{sheet:"Input1"})
A part the libraries lack, symbol and footprint: kelvin.lib.create({register:true,name:"X1",reference:"U",package:{type:"soic",pins:4,pitch:1.27,body:[3.9,2.6],span:6,lead_length:0.7,lead_width:0.4},pins:["VCC","GND","IN","OUT"],pin_type:"passive"}); types connector dip chip soic sot qfp qfn bga, or pads
SIMULATE kelvin.sim.run({command:".tran 1u 5m",signals:["V(OUT)"],measure:["max V(OUT)"]}) runs the schematic, or netlist:"title\nV1 in 0 AC 1..." with no design open; in .ac runs Vdb(OUT) is in dB. sim.schematic("amp.cir") with create:true draws the schematic of a SPICE file
IMPORT kelvin.import({file:"old.brd",to:"new.kicad_pro"}): Eagle, Altium, PADS, EasyEDA and more; works with no design open. kelvin.conflicts("amp.kicad_sch") lists Git merge conflicts, with take:["ours","theirs"] resolves them
A part with no symbol, such as a fiducial or logo: kelvin.apply("board.place_footprint",{footprint:"Fiducial:Fiducial_1mm_Mask2mm",at:[mm(5),mm(5)],reference:"FID1",board_only:true})
OTHER EDITS kelvin.apply("board.command",{at:[mm(10),mm(5)]}), lengths in nm: search names commands and arguments."#;

#[cfg(test)]
mod tests {
    use crate::do_tool::instructions;

    #[test]
    fn the_instructions_fit_what_claude_code_passes_on() {
        for attached in [false, true] {
            let length = instructions(attached).chars().count();
            assert!(length <= 2_500, "the instructions are at most 2,500 characters: {length}");
        }
    }
}

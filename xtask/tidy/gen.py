import json, pathlib
R, C, L, D, LED = "Device:R", "Device:C", "Device:L", "Device:D", "Device:LED"
J2, J3, J4 = "Connector_Generic:Conn_01x02", "Connector_Generic:Conn_01x03", "Connector_Generic:Conn_01x04"
def parts(**given):
    return {ref: {"symbol": s, "value": v} for ref, (s, v) in given.items()}
circuits = {}
def circuit(name, nets, **given):
    circuits[name] = {"parts": parts(**given), "nets": nets}

circuit("rc_filter", {"IN": ["J1.1", "R1.1"], "OUT": ["R1.2", "C1.1", "J2.1"], "GND": ["J1.2", "C1.2", "J2.2"]},
    J1=(J2, "in"), R1=(R, "1k"), C1=(C, "100n"), J2=(J2, "out"))
circuit("opamp_inverting", {"IN": ["J1.1", "R1.1"], "INV": ["R1.2", "R2.1", "U1.2"], "OUT": ["R2.2", "U1.1", "J2.1"], "BIAS": ["U1.3", "R3.1"], "+12V": ["U1.8", "C1.1"], "-12V": ["U1.4", "C2.1"], "GND": ["J1.2", "R3.2", "C1.2", "C2.2", "J2.2"]},
    J1=(J2, "in"), R1=(R, "10k"), R2=(R, "100k"), R3=(R, "9.1k"), U1=("Amplifier_Operational:LM358", "LM358"), C1=(C, "100n"), C2=(C, "100n"), J2=(J2, "out"))
circuit("common_emitter", {"IN": ["J1.1", "C1.1"], "BASE": ["C1.2", "R1.2", "R2.1", "Q1.2"], "COL": ["Q1.1", "R3.2", "C3.1"], "EMIT": ["Q1.3", "R4.1", "C2.1"], "OUT": ["C3.2", "J2.1"], "+12V": ["R1.1", "R3.1", "J3.1"], "GND": ["J1.2", "R2.2", "R4.2", "C2.2", "J2.2", "J3.2"]},
    J1=(J2, "in"), C1=(C, "1u"), R1=(R, "47k"), R2=(R, "10k"), Q1=("Transistor_BJT:BC547", "BC547"), R3=(R, "4.7k"), R4=(R, "1k"), C2=(C, "10u"), C3=(C, "1u"), J2=(J2, "out"), J3=(J2, "supply"))
circuit("ldo", {"VIN": ["J1.1", "D1.2"], "+5V": ["D1.1", "U1.3", "C1.1"], "+3V3": ["U1.2", "C2.1", "R1.1", "J2.1"], "LEDA": ["R1.2", "D2.2"], "GND": ["J1.2", "U1.1", "C1.2", "C2.2", "D2.1", "J2.2"]},
    J1=(J2, "power in"), D1=(D, "1N5819"), U1=("Regulator_Linear:AMS1117-3.3", "AMS1117-3.3"), C1=(C, "10u"), C2=(C, "22u"), R1=(R, "1k"), D2=(LED, "PWR"), J2=(J2, "3V3 out"))
circuit("buck", {"+12V": ["J1.1", "U1.1", "C1.1", "U1.5"], "SW": ["U1.2", "D1.1", "L1.1"], "+5V": ["L1.2", "C2.1", "U1.4", "J2.1"], "GND": ["J1.2", "C1.2", "D1.2", "C2.2", "U1.3", "J2.2"]},
    J1=(J2, "12V in"), C1=(C, "100u"), U1=("Regulator_Switching:LM2596S-5", "LM2596S-5"), D1=("Device:D_Schottky", "SS34"), L1=(L, "33u"), C2=(C, "220u"), J2=(J2, "5V out"))
circuit("timer555", {"+5V": ["U1.8", "U1.4", "R1.1", "C3.1", "J1.1"], "DIS": ["R1.2", "R2.1", "U1.7"], "THR": ["R2.2", "U1.6", "U1.2", "C1.1"], "CTRL": ["U1.5", "C2.1"], "OUT": ["U1.3", "R3.1"], "LEDA": ["R3.2", "D1.2"], "GND": ["U1.1", "C1.2", "C2.2", "D1.1", "C3.2", "J1.2"]},
    U1=("Timer:NE555P", "NE555"), R1=(R, "10k"), R2=(R, "68k"), C1=(C, "10u"), C2=(C, "10n"), R3=(R, "330"), D1=(LED, "blink"), C3=(C, "100n"), J1=(J2, "5V"))
circuit("mcu_crystal", {"+5V": ["U1.7", "U1.20", "U1.21", "C3.1", "C4.1", "C5.1", "R1.1"], "XTAL1": ["U1.9", "Y1.1", "C1.1"], "XTAL2": ["U1.10", "Y1.2", "C2.1"], "RESET": ["U1.1", "R1.2", "SW1.1"], "LED": ["U1.19", "R2.1"], "LEDA": ["R2.2", "D1.2"], "TXD": ["U1.3", "J1.1"], "RXD": ["U1.2", "J1.2"], "GND": ["U1.8", "U1.22", "C1.2", "C2.2", "C3.2", "C4.2", "C5.2", "SW1.2", "D1.1", "J1.3"]},
    U1=("MCU_Microchip_ATmega:ATmega328P-P", "ATmega328P"), Y1=("Device:Crystal", "16MHz"), C1=(C, "22p"), C2=(C, "22p"), C3=(C, "100n"), C4=(C, "100n"), C5=(C, "10u"), R1=(R, "10k"), SW1=("Switch:SW_Push", "reset"), R2=(R, "330"), D1=(LED, "D13"), J1=(J3, "serial"))
circuit("usb_esd", {"VBUS": ["J1.A4", "J1.A9", "J1.B4", "J1.B9", "F1.1"], "+5V": ["F1.2", "C1.1", "J2.1"], "D_IN+": ["J1.A6", "J1.B6", "U1.1"], "D_IN-": ["J1.A7", "J1.B7", "U1.3"], "D+": ["U1.6", "J2.3"], "D-": ["U1.4", "J2.2"], "CC1": ["J1.A5", "R1.1"], "CC2": ["J1.B5", "R2.1"], "GND": ["J1.A1", "J1.A12", "J1.B1", "J1.B12", "J1.SH", "R1.2", "R2.2", "U1.2", "C1.2", "J2.4"]},
    J1=("Connector:USB_C_Receptacle_USB2.0_16P", "USB-C"), F1=("Device:Polyfuse", "500mA"), U1=("Power_Protection:USBLC6-2SC6", "USBLC6-2"), R1=(R, "5.1k"), R2=(R, "5.1k"), C1=(C, "4.7u"), J2=(J4, "to board"))
circuits["usb_esd"]["nets"]["+5V"].append("U1.5")
circuit("level_shifter", {"+3V3": ["R1.1", "Q1.1", "J1.1"], "+5V": ["R2.1", "J2.1"], "SDA_LV": ["J1.2", "R1.2", "Q1.2"], "SDA_HV": ["Q1.3", "R2.2", "J2.2"], "GND": ["J1.3", "J2.3"]},
    J1=(J3, "3V3 side"), R1=(R, "10k"), Q1=("Transistor_FET:BSS138", "BSS138"), R2=(R, "10k"), J2=(J3, "5V side"))
circuit("motor_driver", {"+12V": ["J2.1", "D1.1", "M1.1", "C1.1"], "DRAIN": ["M1.2", "D1.2", "Q1.3"], "GATE": ["R1.2", "Q1.1", "R2.1"], "PWM": ["J1.1", "R1.1"], "GND": ["J1.2", "R2.2", "Q1.2", "C1.2", "J2.2"]},
    J1=(J2, "PWM"), R1=(R, "100"), R2=(R, "10k"), Q1=("Transistor_FET:IRLZ44N", "IRLZ44N"), D1=(D, "1N4007"), M1=("Motor:Motor_DC", "M"), C1=(C, "100u"), J2=(J2, "12V"))
circuit("sensor_board", {"+3V3": ["U1.1", "U1.3", "C1.1", "C2.1", "R1.1", "R2.1", "J1.1"], "SCL": ["U1.4", "R1.2", "J1.3"], "SDA": ["U1.6", "R2.2", "J1.4"], "GND": ["U1.2", "U1.5", "C1.2", "C2.2", "J1.2"]},
    U1=("Sensor_Humidity:SHT31-DIS", "SHT31"), C1=(C, "100n"), C2=(C, "1u"), R1=(R, "4.7k"), R2=(R, "4.7k"), J1=(J4, "I2C"))
circuits["sensor_board"]["parts"]["U1"]["symbol"] = "Sensor_Temperature:LM75B"
circuits["sensor_board"]["nets"] = {"+3V3": ["U1.8", "C1.1", "C2.1", "R1.1", "R2.1", "R3.1", "J1.1"], "SCL": ["U1.2", "R1.2", "J1.3"], "SDA": ["U1.1", "R2.2", "J1.4"], "ALERT": ["U1.3", "R3.2"], "GND": ["U1.4", "U1.5", "U1.6", "U1.7", "C1.2", "C2.2", "J1.2"]}
circuits["sensor_board"]["parts"]["R3"] = {"symbol": R, "value": "10k"}
# a 40 part board: regulator, MCU, sensor, outputs
big = dict(circuits["mcu_crystal"]["parts"])
bn = {k: list(v) for k, v in circuits["mcu_crystal"]["nets"].items()}
big.update(parts(J2=(J2, "power in"), D2=(D, "1N5819"), U2=("Regulator_Linear:AMS1117-5.0", "AMS1117-5.0"), C6=(C, "10u"), C7=(C, "22u"),
    U3=("Sensor_Temperature:LM75B", "LM75B"), C8=(C, "100n"), R3=(R, "4.7k"), R4=(R, "4.7k"),
    R5=(R, "1k"), D3=(LED, "status"), R6=(R, "1k"), D4=(LED, "error"), J3=(J4, "I/O"), R7=(R, "220"), R8=(R, "220"),
    Q1=("Transistor_FET:BSS138", "BSS138"), R9=(R, "100"), R10=(R, "100k"), J4=(J2, "load"), D5=(D, "1N4148"),
    R11=(R, "10k"), C9=(C, "100n"), J5=(J2, "sense"), R12=(R, "10k"), C10=(C, "10n"), J6=(J2, "button"), R13=(R, "10k")))
def put(net, *pins):
    bn.setdefault(net, []).extend(pins)
put("VIN", "J2.1", "D2.2"); put("+12V", "D2.1", "U2.3", "C6.1", "J4.1", "D5.1"); put("+5V", "U2.2", "C7.1", "U3.8", "C8.1", "R3.1", "R4.1", "R13.1")
put("GND", "J2.2", "U2.1", "C6.2", "C7.2", "U3.4", "U3.5", "U3.6", "U3.7", "C8.2", "D3.1", "D4.1", "Q1.2", "R10.2", "C9.2", "J5.2", "C10.2", "J6.2")
put("SCL", "U1.28", "U3.2", "R3.2"); put("SDA", "U1.27", "U3.1", "R4.2")
put("STATUS", "U1.4", "R5.1"); put("STATA", "R5.2", "D3.2"); put("ERROR", "U1.5", "R6.1"); put("ERRA", "R6.2", "D4.2")
put("IO1", "U1.11", "R7.1"); put("IO1_OUT", "R7.2", "J3.1"); put("IO2", "U1.12", "R8.1"); put("IO2_OUT", "R8.2", "J3.2"); put("IO3", "U1.13", "J3.3"); put("IO4", "U1.14", "J3.4")
put("DRIVE", "U1.15", "R9.1"); put("GATE", "R9.2", "Q1.1", "R10.1"); put("LOAD", "Q1.3", "J4.2", "D5.2")
put("SENSE_IN", "J5.1", "R11.1"); put("SENSE", "R11.2", "C9.1", "U1.23")
put("BTN_IN", "J6.1", "R12.1"); put("BTN", "R12.2", "C10.1", "R13.2", "U1.6")
circuits["board40"] = {"parts": big, "nets": bn}
circuit("esp_led", {"+3V3": ["J1.1", "R1.1", "C1.1"], "EN": ["R1.2", "C2.1", "SW1.1"], "GND": ["J1.2", "C1.2", "C2.2", "SW1.2"]}, J1=(J2, "3V3"), R1=(R, "10k"), C1=(C, "100n"), C2=(C, "1u"), SW1=("Switch:SW_Push", "EN"))
circuit("divider", {"VIN": ["J1.1", "R1.1"], "MID": ["R1.2", "R2.1", "J2.1"], "GND": ["J1.2", "R2.2", "J2.2"]}, J1=(J2, "in"), R1=(R, "10k"), R2=(R, "10k"), J2=(J2, "tap"))
circuit("leds", {"+5V": ["R1.1", "R2.1", "R3.1"], "A": ["R1.2", "D1.2"], "B": ["R2.2", "D2.2"], "C": ["R3.2", "D3.2"], "GND": ["D1.1", "D2.1", "D3.1"]}, R1=(R, "330"), R2=(R, "330"), R3=(R, "330"), D1=(LED, "red"), D2=(LED, "green"), D3=(LED, "blue"))
circuit("lc_pi", {"IN": ["J1.1", "C1.1", "L1.1"], "MID": ["L1.2", "C2.1", "L2.1"], "OUT": ["L2.2", "C3.1", "J2.1"], "GND": ["J1.2", "C1.2", "C2.2", "C3.2", "J2.2"]}, J1=(J2, "in"), C1=(C, "330p"), L1=(L, "1u"), C2=(C, "680p"), L2=(L, "1u"), C3=(C, "330p"), J2=(J2, "out"))
circuit("noninverting", {"IN": ["J1.1", "U1.3"], "INV": ["U1.2", "R1.1", "R2.1"], "OUT": ["U1.1", "R2.2", "J2.1"], "+5V": ["U1.8", "C1.1"], "GND": ["R1.2", "U1.4", "C1.2", "J1.2", "J2.2"]}, J1=(J2, "in"), U1=("Amplifier_Operational:LM358", "LM358"), R1=(R, "1k"), R2=(R, "9k"), C1=(C, "100n"), J2=(J2, "out"))
circuit("rs485", {"+5V": ["U1.8", "C1.1"], "RO": ["U1.1", "J1.1"], "DE": ["U1.2", "U1.3", "J1.2"], "DI": ["U1.4", "J1.3"], "A": ["U1.6", "R1.1", "D1.2", "J2.1"], "B": ["U1.7", "R1.2", "D2.2", "J2.2"], "GND": ["U1.5", "C1.2", "D1.1", "D2.1", "J1.4", "J2.3"]}, U1=("Interface_UART:MAX485E", "MAX485"), C1=(C, "100n"), R1=(R, "120"), D1=("Device:D_TVS", "SM712"), D2=("Device:D_TVS", "SM712"), J1=(J4, "logic"), J2=(J3, "bus"))
circuit("bridge_rectifier", {"AC1": ["J1.1", "D1.2", "D3.1"], "AC2": ["J1.2", "D2.2", "D4.1"], "+12V": ["D1.1", "D2.1", "C1.1", "J2.1"], "GND": ["D3.2", "D4.2", "C1.2", "J2.2"]}, J1=(J2, "AC"), D1=(D, "1N4007"), D2=(D, "1N4007"), D3=(D, "1N4007"), D4=(D, "1N4007"), C1=(C, "1000u"), J2=(J2, "DC"))
circuit("pullups", {"+3V3": ["R1.1", "R2.1", "R3.1"], "A": ["R1.2", "J1.1", "SW1.1"], "B": ["R2.2", "J1.2", "SW2.1"], "C": ["R3.2", "J1.3", "SW3.1"], "GND": ["SW1.2", "SW2.2", "SW3.2", "J1.4"]}, R1=(R, "10k"), R2=(R, "10k"), R3=(R, "10k"), SW1=("Switch:SW_Push", "A"), SW2=("Switch:SW_Push", "B"), SW3=("Switch:SW_Push", "C"), J1=(J4, "keys"))
pathlib.Path(__file__).with_name("circuits.json").write_text(json.dumps(circuits, indent=1) + "\n")
print(len(circuits))

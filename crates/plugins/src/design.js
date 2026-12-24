"use strict";
(() => {
  const k = globalThis.kelvin;
  const PLAIN = ["Reference", "Value", "Footprint"];
  const isObject = (value) => typeof value === "object" && value !== null && !Array.isArray(value);
  const natural = (a, b) => {
    const [, x, m] = a.match(/^(\D*)(\d*)/);
    const [, y, n] = b.match(/^(\D*)(\d*)/);
    return x < y ? -1 : x > y ? 1 : Number(m) - Number(n) || (a < b ? -1 : a > b ? 1 : 0);
  };

  return ({ call, bad, edit, hide }) => {
    const fieldsOf = (held, set) => new Proxy(held, {
      set: (target, name, text) => {
        if (typeof name === "string" && target[name] !== text) set({ [name]: text === undefined ? null : text });
        target[name] = text;
        return true;
      },
      deleteProperty: (target, name) => {
        if (name in target) set({ [name]: null });
        delete target[name];
        return true;
      },
    });

    const matcher = (pattern) => {
      const texts = [].concat(pattern).flatMap((one) => String(one).split(",")).map((one) => one.trim()).filter(Boolean);
      const tests = texts.map((one) => new RegExp("^" + one.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\?/g, ".") + "$", "i"));
      return (text) => tests.some((test) => test.test(text ?? ""));
    };

    const boardRows = () => new Map((call("summary").board ? call("find", { kind: "part", fields: ["ref", "id", "value", "footprint", "x", "y", "rot", "side", "locked", "dnp", "x1", "y1", "x2", "y2"], limit: 1000000 }).parts : []).map((row) => [row.ref, row]));

    const parts = (filter) => {
      const wanted = filter === undefined ? () => true : typeof filter === "string" || Array.isArray(filter) ? (() => { const test = matcher(filter); return (row) => test(row.ref); })() : (() => {
        if (!isObject(filter)) throw bad("kelvin.parts", "give nothing, a reference such as \"R*\", or an object of row values", 'kelvin.parts("R*"), kelvin.parts({value: "10k"})');
        const tests = Object.entries(filter).map(([name, value]) => [name, typeof value === "string" || Array.isArray(value) ? matcher(value) : (one) => one === value]);
        return (row) => tests.every(([name, test]) => test(name in row ? row[name] : row.fields[name]));
      })();
      const board = boardRows();
      let wired;
      const netsOf = (ref) => {
        if (!wired) {
          wired = new Map();
          for (const { ref, number, net } of call("find", { kind: "pin", fields: ["ref", "number", "net"], limit: 1000000 }).pins) (wired.get(ref) ?? wired.set(ref, {}).get(ref))[number] = net ?? null;
        }
        return new Proxy(wired.get(ref) ?? {}, {
          set: (held, pin, net) => {
            edit({ ref, pins: { [pin]: net ?? null } });
            held[pin] = net ?? null;
            return true;
          },
        });
      };
      const made = new Map();
      const add = (ref, given) => {
        const { fields, flags, seat, ...rest } = given;
        const seated = (change) => edit({ id: seat.id, ...change });
        const set = (name, value) => edit({ ref, [name]: value });
        const row = {};
        const live = (name, value, enumerable) => Object.defineProperty(row, name, { enumerable, configurable: true, get: () => value, set: (next) => { if (next !== value) set(name, value = next); } });
        const fixed = (name, value, enumerable) => Object.defineProperty(row, name, { enumerable, value });
        fixed("ref", ref, true);
        live("value", rest.value, true);
        live("footprint", rest.footprint, true);
        const extra = Object.keys(fields).length > 0;
        fixed("fields", fieldsOf(fields, (change) => edit({ ref, fields: change })), extra);
        for (const [name, on] of Object.entries(flags)) live(name, on, name === "dnp" ? on : !on);
        if (rest.symbol) Object.defineProperty(row, "pins", { enumerable: false, configurable: true, get: () => netsOf(ref) });
        fixed("symbol", rest.symbol, false);
        fixed("sheet", rest.sheet, false);
        fixed("units", rest.units, false);
        fixed("placed", Boolean(seat), !seat && board.size > 0);
        if (seat) {
          for (const name of ["x", "y"]) {
            let value = seat[name];
            Object.defineProperty(row, name, { enumerable: true, get: () => value, set: (next) => { value = next; seated({ pos: [row.x, row.y] }); } });
          }
          let angle = seat.rot ?? 0;
          Object.defineProperty(row, "rot", { enumerable: true, get: () => angle, set: (next) => { angle = next; seated({ angle: next }); } });
          let side = seat.side;
          Object.defineProperty(row, "side", { enumerable: true, get: () => side, set: (next) => { side = next; seated({ layer: next }); } });
          let locked = seat.locked ?? false;
          Object.defineProperty(row, "locked", { enumerable: locked, get: () => locked, set: (next) => { locked = next; seated({ locked: next }); } });
          for (const name of ["x1", "y1", "x2", "y2"]) fixed(name, seat[name], false);
          fixed("id", seat.id, false);
        }
        made.set(ref, row);
      };
      const symbols = new Map();
      if (k.documents().some((one) => one.kind === "schematic")) {
        const libs = new Map(call("find", { kind: "symbol", fields: ["ref", "lib", "sheet"], limit: 1000000 }).symbols.map((row) => [row.ref, row]));
        for (const row of k.query("symbol.fields").rows) {
          const known = symbols.get(row.reference);
          if (known) known.units += 1;
          else symbols.set(row.reference, { ...row, units: 1, symbol: libs.get(row.reference)?.lib, sheet: libs.get(row.reference)?.sheet });
        }
      }
      for (const [ref, row] of symbols) {
        const { Reference, Value, Footprint, ...fields } = row.fields;
        for (const name of ["Datasheet", "Description"]) Object.defineProperty(fields, name, { value: fields[name] ?? "", enumerable: false, writable: true, configurable: true });
        add(ref, { value: Value, footprint: Footprint, fields, symbol: row.symbol, sheet: row.sheet, units: row.units, seat: board.get(ref), flags: { dnp: row.dnp, in_bom: !row.exclude_from_bom, on_board: !row.exclude_from_board, in_pos: !row.exclude_from_pos_files } });
      }
      const extra = [...board].filter(([ref]) => !symbols.has(ref));
      if (extra.length) {
        const texts = new Map();
        for (const one of call("find", { kind: "field", fields: ["on", "ref", "field", "text"], limit: 1000000 }).fields) {
          if (one.on !== "board" || PLAIN.includes(one.field) || !one.text) continue;
          (texts.get(one.ref) ?? texts.set(one.ref, {}).get(one.ref))[one.field] = one.text;
        }
        for (const [ref, seat] of extra) add(ref, { value: seat.value, footprint: seat.footprint, fields: texts.get(ref) ?? {}, seat, flags: { dnp: Boolean(seat.dnp) } });
      }
      return [...made.values()].filter(wanted).sort((a, b) => natural(a.ref, b.ref));
    };

    const COLUMNS = {
      reference: (group) => group.refs.join(", "), references: (group) => group.refs.join(", "), refs: (group) => group.refs.join(", "), ref: (group) => group.refs.join(", "), designator: (group) => group.refs.join(", "),
      quantity: (group) => group.refs.length, qty: (group) => group.refs.length, count: (group) => group.refs.length,
      value: (group) => group.value, comment: (group) => group.value, footprint: (group) => group.footprint, symbol: (group) => group.symbol,
    };
    const pick = (fields, name) => fields[name] ?? fields[Object.keys(fields).find((one) => one.toLowerCase() === name.toLowerCase())] ?? "";

    const bom = (options = {}) => {
      const { columns = ["Reference", "Value", "Footprint", "Quantity"], group_by = ["value", "footprint"], dnp = false, path, ...rest } = Array.isArray(options) ? { columns: options } : options;
      if (Object.keys(rest).length) throw bad("kelvin.bom", `${Object.keys(rest)[0]} is not an option`, 'kelvin.bom({columns: ["Reference", "Value", "Footprint", "Quantity", "MPN"], path: "bom.csv"})');
      const wide = columns.filter((name) => !(name.toLowerCase() in COLUMNS));
      const groups = new Map();
      for (const part of parts()) {
        if (part.in_bom === false || (part.dnp && !dnp)) continue;
        const values = [...group_by.map((name) => (name in part ? part[name] : pick(part.fields, name))), ...wide.map((name) => pick(part.fields, name)), part.dnp];
        const key = JSON.stringify(values);
        const group = groups.get(key) ?? groups.set(key, { refs: [], value: part.value, footprint: part.footprint, symbol: part.symbol, fields: part.fields }).get(key);
        group.refs.push(part.ref);
      }
      const rows = [...groups.values()].map((group) => Object.fromEntries(columns.map((name) => [name, COLUMNS[name.toLowerCase()]?.(group) ?? pick(group.fields, name)])));
      return path === undefined ? rows : hide(write(path, rows), { rows });
    };

    const cell = (value) => {
      const text = value === undefined || value === null ? "" : typeof value === "object" ? JSON.stringify(value) : String(value);
      return /[",\t\r\n]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
    };
    const table = (rows, separator) => {
      const names = Array.isArray(rows[0]) ? null : [...new Set(rows.flatMap((row) => Object.keys(row)))];
      const lines = names ? [names, ...rows.map((row) => names.map((name) => row[name]))] : rows;
      return lines.map((row) => row.map(cell).join(separator)).join("\n") + "\n";
    };
    const write = (path, data) => {
      if (typeof path !== "string" || !path.trim()) throw bad("kelvin.write", "path is the name of a file in the project folder", 'kelvin.write("bom.csv", rows), kelvin.write("answer.json", {ok: true})');
      if (data === undefined) throw bad("kelvin.write", "nothing to write", 'kelvin.write("answer.json", {ok: true})');
      const rows = Array.isArray(data) && data.length > 0 && data.every((row) => typeof row === "object" && row !== null);
      const text = typeof data === "string" ? data : /\.(csv|tsv)$/i.test(path) && rows ? table(data, /\.tsv$/i.test(path) ? "\t" : ",") : JSON.stringify(data, null, 2) + "\n";
      return call("file_write", { path, text });
    };

    return { parts, bom, write, read: (path) => (/\.pdf$/i.test(path) ? call("datasheet_read", { file: path }) : call("file_read", { path })), files: (path) => call("file_list", { path }) };
  };
})();

// Checks the demos of website/site.js against what Quayra itself does:
//   bun tests/website.mjs
import assert from "node:assert/strict";
import { calculate, configLines, dockSizes, rank, search } from "../website/site.js";

// The cases of src/features/calculator, and what it refuses.
for (const [text, result] of [
  ["125 * 48", "6000"], ["2 + 3 * 4", "14"], ["(2 + 3) * 4", "20"], ["2 ^ 3 ^ 2", "512"], ["-2 ^ 2", "4"],
  ["10 % 4", "2"], ["sqrt(16) + abs(-3)", "7"], ["1 / 3", "0.3333333333"], ["0.1 + 0.2", "0.3"], ["1 / 10000000", "0.0000001"],
  ["5", null], ["1 / 0", null], ["1 / (1 / 0)", null], ["1.2.3 + 1", null], ["2 +", null], ["sqrt(-1)", null], ["notepad", null], ["", null],
]) assert.equal(calculate(text), result, text);

// The order the launcher of Quayra 0.2.0 gives for the same apps, open windows, and commands.
for (const [query, titles] of [
  ["ca", "Camera | Calendar | Calculator | Live captions | Character Map | Disk Cleanup | Clear clipboard history | Command Prompt"],
  ["left", "Move window to left half"],
  ["cl", "Clock | Disk Cleanup | Clipboard history | Clear clipboard history | Calendar | Calculator | Control Panel | Quick controls"],
  ["sho", "Switch between light and dark mode"],
  ["wifi", "Quick controls"],
  ["sett", "Settings | Quayra settings | Switch between light and dark mode"],
  ["holiday", "Holiday plan - Notepad"],
  ["ferry", "Ferry timetable - Microsoft Edge"],
  ["down", "Downloads | System menu"],
  ["notepad", "Notepad | Holiday plan - Notepad"],
  ["edge", "Microsoft Edge | Ferry timetable - Microsoft Edge"],
]) assert.equal(search(query).map((row) => row.title).join(" | "), titles, query);
assert.deepEqual(search("125 * 48").map((row) => row.title), ["= 6000"]);
assert.equal(search("gh slint")[0].title, "GitHub: slint");
assert.equal(search("").length, 8);
assert.equal(search("zzzz").length, 0);

// Text from the visitor must not end the string it is in.
assert.equal(configLines("quicklink", { name: 'a"b', keyword: "k", url: "C:\\x" }), '[[quicklinks]]\nname = "a\\"b"\nkeyword = "k"\nurl = "C:\\\\x"');
assert.equal(configLines("snippet", { name: "n", keyword: "k", text: "1\n2" }), '[[snippets]]\nname = "n"\nkeyword = "k"\ntext = "1\\n2"');
assert.equal(configLines("folders", { folders: "D:\\Projects\n\n E:\\ \n" }), 'folders = ["D:\\\\Projects", "E:\\\\"]');
assert.equal(configLines("city", { city: "Lembang", latitude: "-6.81", longitude: "107" }), 'city = "Lembang"\nlatitude = -6.81\nlongitude = 107.0');

// The strip of the Dock with ten icons, as its window reported it.
assert.equal(dockSizes(10, 44, 60, 0, 0).strip, 536);
assert.equal(dockSizes(10, 44, 60, 0, 1).strip, 576);
assert.ok(dockSizes(10, 44, 60, 0, 0).sizes.every((size) => size === 44));
const near = dockSizes(10, 44, 60, 0, 1).sizes;
assert.ok(Math.max(...near) > 58 && near[0] === 44);

// The search in the documentation: titles first, whole words from their start, and no trouble with symbols.
const entries = [
  { title: "Dock", detail: "Drop files on an app", chapter: "Dock" },
  { title: "Shelf", detail: "Drag a file onto the bar", chapter: "Top bar" },
  { title: "Drag a pin", detail: "Changes the order", chapter: "Dock" },
];
const titles = (text) => rank(entries, text).map(({ title }) => title);
assert.deepEqual(titles("drag"), ["Drag a pin", "Shelf"]);
assert.deepEqual(titles("dock order"), ["Drag a pin"]);
assert.deepEqual(titles("rag"), []);
assert.deepEqual(rank([{ title: "Wi-Fi", detail: "Right-click", chapter: "Top bar" }], "wifi click").length, 1);
assert.deepEqual(titles("(["), []);
assert.deepEqual(titles(""), ["Dock"]);
console.log("ok");

// Runs the page of examples/surface without a browser, and compares each picture with the one of the program.
// node page.mjs <surface.wasm> <folder of the pictures> [typeface]
import { readFileSync } from "node:fs";

const [wasm, folder, typeface] = process.argv.slice(2);
const { instance } = await WebAssembly.instantiate(readFileSync(wasm)); // it asks for nothing from outside
const rust = instance.exports;

function give(data) {
  const at = rust.room(data.length);
  new Uint8Array(rust.memory.buffer, at, data.length).set(data);
  return rust.typeface();
}
console.log(`not a typeface: ${give(new TextEncoder().encode("this is a text, and not a typeface"))}`);
if (typeface) console.log(`a typeface: ${give(readFileSync(typeface))}`);

for (let n = 0; n < 8; n++) {
  const painted = rust.tell(n);
  const file = readFileSync(`${folder}/${n}.pam`);
  const start = file.indexOf("ENDHDR\n") + 7;
  const size = rust.width() * rust.height() * 4;
  const here = new Uint8Array(rust.memory.buffer, rust.pixels(), size), there = file.subarray(start);
  let most = 0, count = 0;
  for (let i = 0; i < Math.max(size, there.length); i++) {
    const far = Math.abs((here[i] ?? 999) - (there[i] ?? 999));
    if (far) count++;
    most = Math.max(most, far);
  }
  console.log(`${n}: painted ${painted}, ${count} of ${size} differ, by ${most} at most`);
}

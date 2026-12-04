// A sumi-designer project's text from the file's bytes (the user, 2026-11-20): plain JSON (.designer-proj), the same
// JSON in gzip (.designer-projz), or the package, a tar.gz with the project and its texture maps and asset files
// (.designer-projx; only the project is read here). The browser's own gzip (DecompressionStream), no library.
// The same file is in sumi-designer-viewer (src/) and sumi-contract-web (client/src/): change both.

/** What a file input should offer */
export const projectAccept = ".designer-proj,.designer-projz,.designer-projx";

/** The extensions, for lists of files */
export const projectExtension = /\.designer-proj[zx]?$/i;

export async function projectText(data: ArrayBuffer | Uint8Array): Promise<string> {
  let b = data instanceof Uint8Array ? data : new Uint8Array(data);
  if (b[0] === 0x1f && b[1] === 0x8b) b = await gunzip(b);
  if (isTar(b)) b = projectInTar(b);
  return new TextDecoder().decode(b);
}

async function gunzip(b: Uint8Array): Promise<Uint8Array> {
  const s = new Blob([b.slice()]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Uint8Array(await new Response(s).arrayBuffer());
}

const text = (b: Uint8Array) => {
  const end = b.indexOf(0);
  return new TextDecoder().decode(end < 0 ? b : b.subarray(0, end));
};

function isTar(b: Uint8Array): boolean {
  return b.length >= 512 && text(b.subarray(257, 262)) === "ustar";
}

/** The project at the root of a tar (ustar, as sumi-designer's FolderPack writes it) */
function projectInTar(b: Uint8Array): Uint8Array {
  for (let at = 0; at + 512 <= b.length; ) {
    const h = b.subarray(at, at + 512);
    if (h.every((x) => x === 0)) break;
    const prefix = text(h.subarray(345, 500));
    const name = (prefix ? prefix + "/" : "") + text(h.subarray(0, 100));
    const size = parseInt(text(h.subarray(124, 136)).trim() || "0", 8);
    const type = h[156];
    const data = at + 512;
    if ((type === 0x30 || type === 0) && !name.includes("/") && /\.(designer-proj|sumi-proj)$/i.test(name)) return b.subarray(data, data + size);
    at = data + Math.ceil(size / 512) * 512;
  }
  throw new Error("The package has no project in it");
}

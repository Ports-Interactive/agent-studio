// node scripts/release/put-notes.mjs <notes.md>: puts the section of the newest version into CHANGELOG.md, with its line ends.
import { readFileSync, writeFileSync } from 'node:fs';
const notes = readFileSync(process.argv[2], 'utf8').replaceAll('\r\n', '\n').trim();
const heading = /^## (\S+) - /.exec(notes);
const text = readFileSync('CHANGELOG.md', 'utf8');
const crlf = text.includes('\r\n');
const lf = text.replaceAll('\r\n', '\n');
const from = lf.indexOf(`## ${heading[1]} - `);
const to = lf.indexOf('\n## ', from) + 1;
if (from < 0 || to < from) throw new Error('sections not found');
const next = `${lf.slice(0, from)}${notes}\n\n${lf.slice(to)}`;
writeFileSync('CHANGELOG.md', crlf ? next.replaceAll('\n', '\r\n') : next);
console.log(crlf ? 'kept CRLF' : 'kept LF');

// Code native-text.test.ts records what highlight.js makes of, for the native window's own colors.

/** Some code in each language replies often hold, with what colors differently in it. */
export const codeSamples: [language: string, code: string][] = [
  [
    'typescript',
    `import { type Row, pick } from './rows';

/** Keeps what shows. @param limit how many */
export abstract class Shown<T extends Row = Row> implements Iterable<T> {
  static #count = 0x1f;
  private readonly rows: Map<string, T[]> = new Map();

  constructor(protected limit?: number) {
    super();
  }

  async *[Symbol.iterator](): AsyncGenerator<T> {
    for (const [id, row] of this.rows) if (id !== 'none') yield row!;
  }
}

type Keys<T> = { [K in keyof T]?: T[K] extends string ? K : never }[keyof T];
const re = /^[a-z]+\\/(\\d{2,})$/giu.test(\`row \${pick(1_000n, 1.5e-3)} of \${\`n\${1}\`}\`);
// eslint-disable-next-line
enum Mode { Dark = 'dark', Light }
declare module 'x' { export default function f(this: Window, ...rest: any[]): asserts x is null; }
@Component({ selector: 'app' }) class A {}
const View = <T,>(props: Props<T>) => <Row key={1} title="a &amp; b">{props.rows ?? <br />}</Row>;`,
  ],
  [
    'javascript',
    `#!/usr/bin/env node
'use strict';
const fs = require('fs'), { join } = require("path");
var undefined_ = null, on = true, value = NaN;
function* walk(folder = '.', { deep = false } = {}) {
  try {
    for (const name of fs.readdirSync(folder)) yield join(folder, name);
  } catch (error) { throw new TypeError(\`no \${folder}\`, { cause: error }); }
  finally { debugger; }
}
class Tree extends Node { get size() { return this.#n; } static set root(value) { delete value.x; } }
walk('a').next().value?.toString().replace(/[/\\]]+/g, (m) => m.length << 2);
const html = <div className="x" {...rest}>text {value} <b>bold</b></div>;
label: while (typeof on === 'boolean' && !(on instanceof Date)) { break label; }
export default async () => await import('./x.js');
/* a block
   of comment TODO: more */`,
  ],
  [
    'tsx',
    `export function Card({ title, children }: { title: string; children?: ReactNode }) {
  const [open, setOpen] = useState<boolean>(false);
  return (
    <section className={clsx('card', open && 'open')} onClick={() => setOpen((o) => !o)}>
      <h2>{title}</h2>
      {open ? children : null}
      <>fragment</>
    </section>
  );
}`,
  ],
  [
    'python',
    `#!/usr/bin/env python3
"""A module's words."""
from __future__ import annotations
import asyncio, re as regex

LIMIT: int = 0b1010 + 0o17 + 0xFF + 1_000 + 3.14e-10 + 2j

@dataclass(frozen=True)
class Row(Base, metaclass=ABCMeta):
    name: str = "x"

    async def fetch(self, *args, key: str | None = None, **kwargs) -> dict[str, int]:
        """Reads it."""
        if key is None or not self.name:  # nothing to do
            raise ValueError(f"no {key!r:>{10}} in {self.name}") from None
        return {k: v for k, v in kwargs.items() if k in ("a", 'b')}

def größe(x, /, y=True): return lambda z: x ** y // z @ print(rb'\\x00' + r"raw\\n")
match value:
    case [1, 2, *rest]: pass
    case _: print("else", end="")
>>> 1 + 1`,
  ],
  [
    'rust',
    `//! A crate's words.
#![deny(warnings)]
use std::{collections::HashMap, fmt::{self, Display}};

/// Keeps rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Rows<'a, T: Display + 'static> where T: Send {
    names: &'a mut HashMap<String, Vec<Option<T>>>,
    pub(crate) count: usize,
}

impl<'a, T> fmt::Display for Rows<'a, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut total = 0_u64; // counted
        'outer: for (i, row) in self.names.iter().enumerate() {
            if let Some(x) = row && i < 0xff { total += x as u64; continue 'outer; }
        }
        write!(f, "{total:>8} {:?} {}", 'c', r#"raw "text""#)?;
        println!("{}", b"bytes\\n".len() as f64 * 1.5e3);
        unsafe { std::mem::transmute::<_, i32>(1.0f32) };
        Ok(())
    }
}
macro_rules! rows { ($($x:expr),* $(,)?) => { vec![$($x),*] }; }
async fn main() -> anyhow::Result<()> { loop { break; } match 3 { 1..=5 | 7 => {}, _ => todo!() } }`,
  ],
  [
    'bash',
    `#!/bin/bash
set -euo pipefail
# Builds everything.
NAME="app-\${1:-dev}" ; export PATH=$HOME/bin:$PATH
if [[ -z "$NAME" && $(uname -s) == 'Linux' ]]; then
  echo "none: \\$x $((1 + 2)) \`date\`" >&2
elif [ $# -gt 0 ]; then exit 1; fi
for file in *.ts src/**/*.rs; do cat "$file" | grep -v '^#' | sort -u > out.txt; done
build() { local n=$1; shift; npm run build -- --mode "$n" "$@" || return 2; }
cat <<'END' > config.json
{ "a": $NAME }
END
git commit -m "fix: it" && echo done
case "$1" in start|stop) systemctl "$1" app ;; *) usage ;; esac
while read -r line; do printf '%s\\n' "\${line,,}"; done < <(ls)`,
  ],
  [
    'powershell',
    `# Lists what is large.
param([Parameter(Mandatory=$true)][string]$Folder = "C:\\Temp", [int]$Top = 10)
$ErrorActionPreference = 'Stop'
function Get-Large { [CmdletBinding()] param($Path)
  Get-ChildItem -Path $Path -Recurse -File |
    Where-Object { $_.Length -gt 1MB -and $_.Name -notlike '*.log' } |
    Sort-Object Length -Descending | Select-Object -First $Top
}
if (Test-Path $Folder) { Get-Large $Folder | ForEach-Object { "$($_.Name): $($_.Length / 1MB) MB" } }
else { Write-Error "No $Folder"; exit 1 }
<# A block
   comment #>
$x = @{ Name = 'a'; Count = 0x1F }; $y = @('a', "b\`n") -join ','
[System.IO.File]::WriteAllText("$env:TEMP\\x.txt", @"
text $x
"@)
try { npm install } catch { $_.Exception.Message } finally { Remove-Item x -Force }`,
  ],
  [
    'json',
    `{
  "name": "app", // jsonc
  "version": 1.5e-3,
  "on": true, "off": false, "none": null,
  "nested": { "list": [1, -2, "three \\"quoted\\" \\u00e9"], "empty": {} }
}`,
  ],
  [
    'yaml',
    `# A workflow
name: Build & test
on: { push: { branches: [main, 'release/*'] }, workflow_dispatch: }
env:
  NODE_VERSION: "24"
  EMPTY: ~
jobs:
  build:
    runs-on: \${{ matrix.os }}
    strategy: &defaults
      matrix: { os: [ubuntu-latest, windows-latest] }
    steps:
      - uses: actions/checkout@v4
        with: { fetch-depth: 0 }
      - name: Run
        if: github.ref == 'refs/heads/main' && !cancelled()
        run: |
          npm ci
          npm test -- --count=3 # not a comment
      - <<: *defaults
        timeout-minutes: 30
        when: 2026-12-22 15:00:00
...`,
  ],
  [
    'html',
    `<!DOCTYPE html>
<html lang="en">
  <head>
    <title>A &amp; B</title>
    <style>
      body > .card:hover { color: #fff; margin: 0 auto; }
    </style>
    <!-- a comment -->
    <script type="module">
      const x = () => document.querySelector('#a')?.remove(); // gone
    </script>
  </head>
  <body class='dark' data-x=1 hidden>
    <img src="a.png" alt="A &quot;b&quot;" /><br>
    <custom-element @click="go()">text</custom-element>
  </body>
</html>`,
  ],
  [
    'xml',
    `<?xml version="1.0" encoding="UTF-8"?>
<project xmlns:x="urn:x"><!-- c --><x:item id="1"><![CDATA[ a < b ]]></x:item>&lt;</project>`,
  ],
  [
    'css',
    `@import url("x.css") screen;
@media (min-width: 600px) and (prefers-color-scheme: dark) {
  :root { --accent: #c4e88c; }
  .card > a:not(.x):hover::before, #id[data-on='1'], ul li + li {
    color: color-mix(in srgb, var(--accent) 50%, transparent);
    padding: calc(1rem - 2px) .5em 0 !important; /* why */
    transition: opacity 120ms ease;
    background: rgba(0, 0, 0, .5) url(a.png) no-repeat;
  }
}
@keyframes spin { from { rotate: 0deg } 50% { opacity: .5 } to { rotate: 1turn } }`,
  ],
  [
    'scss',
    `$gap: 4px;
@mixin card($radius: 8px) { border-radius: $radius; &:hover { @extend %base; } }
.list { @include card(12px); .item { width: math.div(100%, 3); color: darken(#fff, 10%); } }
@each $name, $glyph in $icons { .icon-#{$name}:before { content: $glyph; } } // done`,
  ],
  [
    'sql',
    `-- The newest of each
WITH ranked AS (
  SELECT c.id, COUNT(*) AS n, MAX(created_at) OVER (PARTITION BY c.id ORDER BY n DESC) latest
  FROM chats c LEFT JOIN messages m ON m.chat_id = c.id AND m.text <> 'it''s'
  WHERE c.deleted IS NULL AND c.size BETWEEN 1 AND 2.5e3 GROUP BY c.id HAVING COUNT(*) > 10
)
SELECT * FROM ranked WHERE "name" LIKE '%x%' LIMIT 10;
CREATE TABLE IF NOT EXISTS t (id SERIAL PRIMARY KEY, body VARCHAR(255) NOT NULL DEFAULT '', at TIMESTAMP);
INSERT INTO t (body) VALUES ('a'), (NULL); /* c */ UPDATE t SET body = @x WHERE id = 1;`,
  ],
  [
    'go',
    `package main

import (
	"fmt"
	"net/http"
)

// Row is one.
type Row[T any] struct {
	Name string \`json:"name,omitempty"\`
	next *Row[T]
}

func (r *Row[T]) Walk(ch chan<- int, n ...int) (err error) {
	defer close(ch)
	for i, v := range n {
		if v == 0x1F || i >= 3 { return fmt.Errorf("bad %d: %w", v, err) }
		select { case ch <- v: default: go func() { panic('x') }() }
	}
	var m = map[string]interface{}{"a": nil, "b": true, "c": 1.5e3}
	return nil
}
const Pi = 3.14i`,
  ],
  [
    'java',
    `package com.example.app;

import java.util.*;

/**
 * Keeps rows.
 * @author nobody
 */
@Service(value = "rows")
public final class Rows<T extends Comparable<T>> implements Iterable<T> {
    private static final long LIMIT = 1_000L;
    @Override public Iterator<T> iterator() { return new ArrayList<T>().iterator(); }
    public record Point(int x, double y) {}
    protected int size(final String name) throws IOException {
        if (name == null || name.equals("x\\t")) throw new IllegalStateException("none");
        var total = 0x1F + 'c' + 3.5f; // counted
        for (int i = 0; i < 10; i++) { total += switch (i) { case 1 -> 2; default -> 0; }; }
        String text = """
            a block "of" text
            """;
        return this.count > 0 ? total : super.size(name);
    }
}`,
  ],
  [
    'kotlin',
    `@file:JvmName("Rows")
package app.rows
import kotlin.math.max as larger

data class Row(val name: String, var count: Int = 0) : Base(), Comparable<Row> {
    companion object { const val LIMIT = 1_000L }
    override fun compareTo(other: Row): Int = count.compareTo(other.count)
}
suspend fun <T : Any> List<T>.firstOr(default: () -> T): T {
    val text = "\${this.size} of $default" + """raw"""
    return when (size) { 0 -> default(); in 1..3 -> this[0]; else -> throw Error("x") } // end
}
fun main() = println(listOf(1, 2.5f, 'c', null, true).map { it?.toString() ?: "none" })`,
  ],
  [
    'swift',
    `import SwiftUI

/// A card.
@MainActor struct Card<Content: View>: View {
    @State private var isOpen = false
    let title: String
    var body: some View {
        VStack(spacing: 8) { Text("\\(title) \\(isOpen ? "open" : "closed")").font(.headline) }
            .onTapGesture { withAnimation(.easeOut(duration: 0.2)) { isOpen.toggle() } }
    }
    init?(_ title: String?) throws { guard let title, !title.isEmpty else { return nil }; self.title = title }
}
#if DEBUG
extension Int { static func + (a: Int, b: Int) async -> Int { 0b1010 + 0x1F + 1_000 } }
#endif
let text = #"raw "text" \\#(1)"#; for i in 0..<3 where i > 1 { print(i as Any, #selector(x)) }`,
  ],
  [
    'c',
    `#include <stdio.h>
#define MAX(a, b) ((a) > (b) ? (a) : (b))

typedef struct node { struct node *next; unsigned int count : 3; } node_t;

/* Walks it. */
static inline int walk(const node_t *restrict head, size_t n) {
    for (int i = 0; head != NULL && i < 0x1F; ++i, head = head->next) {
        printf("%d: %s\\n", i, "x" "y"); // each
        if (n == 1.5e-3f) goto done;
    }
done:
    return sizeof(node_t) + 'c';
}
int main(void) { return walk(0, 10UL); }`,
  ],
  [
    'cpp',
    `#pragma once
#include <vector>
namespace app::rows {
template <typename T, std::size_t N = 4>
class Rows final : public Base<T> {
public:
    explicit Rows(std::initializer_list<T> list) noexcept : list_{list} {}
    [[nodiscard]] constexpr auto size() const -> std::size_t override { return list_.size(); }
    ~Rows() = default;
private:
    std::vector<std::unique_ptr<T>> list_;
};
}  // namespace app::rows
int main() {
    auto f = [&, n = 0b101](auto &&x) mutable -> int { return static_cast<int>(x) + n; };
    std::cout << R"(raw "text")" << f(3.5L) << std::endl;
    if (auto *p = new Rows<int>{1, 2}; p != nullptr) delete p;
    try { throw std::runtime_error("x"); } catch (const std::exception &e) { co_return; }
}`,
  ],
  [
    'csharp',
    `using System.Linq;
namespace App.Rows;

/// <summary>Keeps rows.</summary>
[Serializable]
public sealed record Row(string Name, int Count = 0) : IComparable<Row>
{
    public required string Title { get; init; } = $"{Name,10:N2} of {{x}}";
    private const string Path = @"C:\\temp";
    public async Task<int?> ReadAsync(CancellationToken token) => await Task.FromResult(1_000);
    public int CompareTo(Row? other) => other is null ? 1 : Count.CompareTo(other.Count);
}
var rows = from r in list where r.Count > 0 && r.Name != "x" orderby r.Name select new { r.Name };
#region x
foreach (var (key, value) in map) { Console.WriteLine($"{key}: {value}"); } // each
#endregion`,
  ],
  [
    'php',
    `<?php
declare(strict_types=1);
namespace App\\Rows;
use Illuminate\\Support\\{Str, Arr};

/** Keeps rows. */
#[Attribute]
final class Rows extends Model implements \\Countable
{
    public function __construct(private ?string $name = null, protected array $rows = []) {}
    public static function make(string ...$names): static { return new static(implode(', ', $names)); }
    public function count(): int { return $this->rows['x'] ?? count($this->rows) + 0x1F; }
}
$text = "Hello {$name} and $rows[0]\\n" . 'single' . <<<END
  heredoc $name
END;
foreach ($list as $key => $value) { echo $key, PHP_EOL; } // each
fn($x) => $x === true || is_null($x);
?>
<p><?= $text ?></p>`,
  ],
  [
    'ruby',
    `# frozen_string_literal: true
require 'json'

module App
  class Row < Struct.new(:name, :count)
    include Comparable
    attr_reader :title, :size
    LIMIT = 1_000
    def initialize(name:, count: 0, **rest, &block)
      @name = name.to_s.strip; @@all ||= []
      raise ArgumentError, "no #{name.inspect} in #{self.class}" unless name =~ /\\A[a-z]+\\z/i
    end
    def <=>(other) = count <=> other&.count
  end
end
rows = %w[a b].map { |x| [x, { 'k' => 1, sym: :value }] }.to_h
puts <<~TEXT if rows.any? && !$stdout.nil?
  Some #{rows.size} text
TEXT
begin; yield; rescue StandardError => e; ensure; end`,
  ],
  [
    'lua',
    `-- Walks it
local M = {}
function M.walk(list, ...)
  for i, v in ipairs(list) do
    if v ~= nil and i <= 0x1F then print(("%d: %s"):format(i, v .. "\\n")) end
  end
  return #list, true
end
--[[ a block ]]
local text = [[long
string]]
return M`,
  ],
  [
    'diff',
    `diff --git a/src/a.ts b/src/a.ts
index 83db48f..bf2a9d1 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -1,4 +1,4 @@ export function a() {
 same
-gone
+come
*** 1,2 ****`,
  ],
  [
    'markdown',
    `# A title
Text with **bold**, *italic*, \`code\` and [a link](https://example.com "t").

> quoted
- item
1. one

\`\`\`js
const a = 1;
\`\`\`
Under
-----
<b>html</b> ![i](x.png)`,
  ],
  [
    'toml',
    `# The crate
[package]
name = "app" # it
version = "1.5.10"
edition = 2024
[dependencies]
serde = { version = "1", features = ["derive"] }
on = true
at = 2026-12-22T15:00:00Z
[[bin]]
size = 0x1F`,
  ],
  ['ini', '; settings\n[section]\nkey = value\npath="C:\\\\x"\nnumber=42\non=yes\n${var}=1'],
  [
    'makefile',
    `CC := gcc
OBJS = $(patsubst %.c,%.o,$(wildcard *.c))
.PHONY: all clean
all: $(OBJS) ## Builds it
	@echo "Building $@ from $<"
	$(CC) -o app $^
ifeq ($(OS),Windows_NT)
include x.mk
endif`,
  ],
  [
    'graphql',
    `query Rows($first: Int = 10) { rows(first: $first) @include(if: true) { ...RowParts } }
"""A row""" type Row implements Node { id: ID! names: [String!]! } # end`,
  ],
  [
    'r',
    `# Reads it
rows <- read.csv("a.csv", stringsAsFactors = FALSE)
walk <- function(x, n = 10L, ...) { if (is.null(x)) return(NA) else x %>% filter(n > 1e-3) }
for (i in seq_len(3)) print(paste0("r", i))`,
  ],
  [
    'perl',
    `use strict; # x
my ($name, @rest) = @_; my %map = (a => 1, 'b' => 2);
sub walk { my $x = shift; return $x =~ s/(\\w+)\\s/$1/gr if defined $x; }
print "Hello $name\\n" unless $map{a} == 1; foreach my $k (keys %map) { print qq{$k}; }`,
  ],
  [
    'objectivec',
    `#import <Foundation/Foundation.h>
@interface Row : NSObject <NSCopying>
@property (nonatomic, copy) NSString *name;
- (instancetype)initWithName:(NSString *)name;
@end
@implementation Row
- (void)walk { NSLog(@"%@", self.name); if (YES) { [self.name length]; } } // x
@end`,
  ],
  [
    'vbnet',
    `' Reads it
Public Class Row
    Private count As Integer = 1
    Public Function Walk(ByVal name As String) As Boolean
        If name Is Nothing OrElse count > 10 Then Return False
        Console.WriteLine($"x {name}")
        Return True
    End Function
End Class`,
  ],
  [
    'wasm',
    '(module (func $add (param $a i32) (result i32) local.get $a i32.const 1 i32.add) ;; x\n)',
  ],
  [
    'less',
    '@gap: 4px;\n.card { .mixin(); &:hover { width: ~"calc(100% - @{gap})"; } color: fade(#fff, 10%); }',
  ],
  ['shell', '$ npm install\nadded 3 packages\n# whoami\nroot'],
  ['python-repl', '>>> def f(x):\n...     return x * 2\n>>> f(2)\n4'],
  ['php-template', '<div class="a"><?php echo $name; ?></div>'],
  ['plaintext', 'const nothing = "colored";'],
  // Code still being written, and odd code
  ['typescript', 'const text = `never closed ${pick('],
  ['python', 'def f():\n    """never closed'],
  ['html', '<div class="never'],
  ['js', 'a.class.if = <T>(x) => x < y; const b = <never>;\nif (a<b && c>d) {}'],
  ['js', '/* 中文 */ const 名 = "é😀"; // 😀 done\nx = /[😀]/u'],
  ['json', ''],
  ['bash', '\n\n'],
  ['rs', 'let s = "unclosed\nlet t = 1;'],
  ['jsonc', '{ /* c */ "a": 1, }'],
  ['sh', 'echo hi'],
  ['ps1', 'Get-Item x'],
];

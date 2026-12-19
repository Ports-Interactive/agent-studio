//! Small, deterministic OOXML with a displaced range and a second sheet.
//! Exercise real retained file parsing, including sparse columns and pages.
use super::*;
use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

pub fn batch() -> Value {
    let dir = super::super::home().join(crate::id());
    fs::create_dir(&dir).unwrap();
    let guide = dir.join("Trail notes.md");
    let data = dir.join("Stations.tsv");
    let book = dir.join("Trails.xlsx");
    let mut text = "# The coast\n\n**Crossings** on foot, from north to south.\n\n".to_string();
    for i in 1..=400 {
        writeln!(
            text,
            "## Crossing {i}\n\nStop for water at the last village before the cape.\n"
        )
        .unwrap();
    }
    text.push_str("## The last lighthouse\n\nEnd of the trail.\n");
    fs::write(&guide, text).unwrap();
    fs::write(
        &data,
        "Station\tLocation\tWind\nEast\tSão Luís\t-3.6e2\nWest\t東京\t25%\n",
    )
    .unwrap();
    workbook(&book);
    json!({"id":"trail","files":[guide,data,book],"caption":"Stations along the coast"})
}

fn workbook(path: &Path) {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    let mut rows = String::from(
        r#"<row r="4"><c r="C4" t="inlineStr"><is><t>Station</t></is></c><c r="D4" t="inlineStr"><is><t>Latitude</t></is></c><c r="E4" t="inlineStr"><is><t>Visits</t></is></c><c r="AE4" t="inlineStr"><is><t>Marker</t></is></c></row>"#,
    );
    for i in 1..=526 {
        let r = i + 4;
        write!(
            rows,
            r#"<row r="{r}"><c r="C{r}" t="inlineStr"><is><t>Beach {i}</t></is></c><c r="D{r}"><v>-3.{i:03}</v></c><c r="E{r}"><v>{}</v></c><c r="AE{r}" t="inlineStr"><is><t>East {i}</t></is></c></row>"#,
            i * 37
        ).unwrap();
    }
    let mut archive = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let mut write = |name: &str, body: String| {
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(body.as_bytes()).unwrap();
    };
    write("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.into());
    write(
        "_rels/.rels",
        format!(
            r#"<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    );
    write(
        "xl/workbook.xml",
        format!(
            r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Coast" sheetId="1" r:id="rId1"/><sheet name="Notas" sheetId="2" r:id="rId2"/></sheets></workbook>"#
        ),
    );
    write(
        "xl/_rels/workbook.xml.rels",
        format!(
            r#"<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#
        ),
    );
    write(
        "xl/worksheets/sheet1.xml",
        format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>"#),
    );
    write(
        "xl/worksheets/sheet2.xml",
        format!(
            r#"<worksheet xmlns="{MAIN}"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>São Luís</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Farol do norte</t></is></c></row></sheetData></worksheet>"#
        ),
    );
    archive.finish().unwrap();
}

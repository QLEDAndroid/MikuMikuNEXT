//! Reader for DirectX `.x` text files (`xof 0302txt` / `xof 0303txt`).
//!
//! The parser is deliberately tolerant of unknown templates and statements but
//! strict about bounds: every count is validated against [`Limits`] and the
//! remaining byte count before any allocation, and binary/compressed variants
//! are rejected up front.

use crate::encoding::decode_shift_jis;
use crate::error::{FormatError, FormatResult};
use crate::reader::Limits;

use super::types::{XFrame, XMaterial, XMesh, XModel, XSkin, XSkinHeader, XSkinWeights};

/// Maximum nested `Frame` / block depth accepted before failing cleanly.
const MAX_NESTING: usize = 64;

/// Parsed normal vectors plus their per-face indices.
type MeshNormals = (Vec<[f32; 3]>, Vec<[u32; 3]>);

#[derive(Debug, Clone)]
enum Token<'a> {
    Ident(&'a str),
    Number(f32),
    Quoted(String),
    Open,
    Close,
    Semicolon,
    Comma,
    Eof,
}

struct Scanner<'a> {
    buf: &'a [u8],
    pos: usize,
    limits: &'a Limits,
    peeked: Option<Token<'a>>,
}

impl<'a> Scanner<'a> {
    fn new(buf: &'a [u8], limits: &'a Limits) -> Self {
        Self {
            buf,
            pos: 0,
            limits,
            peeked: None,
        }
    }

    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn ensure_remaining(&self, needed: usize, what: &'static str) -> FormatResult<()> {
        if needed > self.remaining() {
            return Err(FormatError::UnexpectedEof(what));
        }
        Ok(())
    }

    fn skip_trivia(&mut self) -> FormatResult<()> {
        loop {
            while self.pos < self.buf.len() && self.buf[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
            if self.pos >= self.buf.len() {
                return Ok(());
            }
            if self.buf[self.pos] == b'#' {
                self.skip_line();
                continue;
            }
            if self.buf[self.pos] == b'/'
                && self.pos + 1 < self.buf.len()
                && self.buf[self.pos + 1] == b'/'
            {
                self.skip_line();
                continue;
            }
            if self.buf[self.pos] == b'/'
                && self.pos + 1 < self.buf.len()
                && self.buf[self.pos + 1] == b'*'
            {
                let rest = &self.buf[self.pos + 2..];
                let end = rest
                    .windows(2)
                    .position(|w| w == b"*/")
                    .ok_or(FormatError::UnexpectedEof("x comment"))?;
                self.pos += 2 + end + 2;
                continue;
            }
            return Ok(());
        }
    }

    fn skip_line(&mut self) {
        while self.pos < self.buf.len() && self.buf[self.pos] != b'\n' {
            self.pos += 1;
        }
    }

    fn scan_next(&mut self) -> FormatResult<Token<'a>> {
        self.skip_trivia()?;
        if self.pos >= self.buf.len() {
            return Ok(Token::Eof);
        }
        match self.buf[self.pos] {
            b'{' => {
                self.pos += 1;
                Ok(Token::Open)
            }
            b'}' => {
                self.pos += 1;
                Ok(Token::Close)
            }
            b';' => {
                self.pos += 1;
                Ok(Token::Semicolon)
            }
            b',' => {
                self.pos += 1;
                Ok(Token::Comma)
            }
            b'"' => self.scan_quoted(),
            _ => self.scan_word(),
        }
    }

    fn scan_quoted(&mut self) -> FormatResult<Token<'a>> {
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            if self.pos >= self.buf.len() {
                return Err(FormatError::UnexpectedEof("x quoted string"));
            }
            let byte = self.buf[self.pos];
            if byte == b'"' {
                self.pos += 1;
                break;
            }
            if byte == b'\\' && self.pos + 1 < self.buf.len() {
                let escaped = self.buf[self.pos + 1];
                if escaped == b'"' || escaped == b'\\' {
                    out.push(escaped);
                    self.pos += 2;
                    continue;
                }
            }
            out.push(byte);
            self.pos += 1;
            if out.len() > self.limits.max_string_bytes {
                return Err(FormatError::CountLimitExceeded {
                    what: "x string bytes",
                    count: out.len() as u64,
                    max: self.limits.max_string_bytes,
                });
            }
        }
        Ok(Token::Quoted(decode_shift_jis(&out)))
    }

    fn scan_word(&mut self) -> FormatResult<Token<'a>> {
        let start = self.pos;
        while self.pos < self.buf.len() {
            let byte = self.buf[self.pos];
            if byte.is_ascii_whitespace() || matches!(byte, b'{' | b'}' | b';' | b',' | b'"') {
                break;
            }
            self.pos += 1;
        }
        let raw = &self.buf[start..self.pos];
        let text = std::str::from_utf8(raw).map_err(|_| FormatError::Malformed("x token"))?;
        if let Ok(number) = text.parse::<f32>() {
            if !number.is_finite() {
                return Err(FormatError::InvalidValue {
                    context: "x number",
                    value: 0,
                });
            }
            Ok(Token::Number(number))
        } else {
            Ok(Token::Ident(text))
        }
    }

    fn next(&mut self) -> FormatResult<Token<'a>> {
        match self.peeked.take() {
            Some(token) => Ok(token),
            None => self.scan_next(),
        }
    }

    fn peek(&mut self) -> FormatResult<&Token<'a>> {
        if self.peeked.is_none() {
            self.peeked = Some(self.scan_next()?);
        }
        Ok(self.peeked.as_ref().expect("peeked just populated"))
    }

    fn next_is_open(&mut self) -> FormatResult<bool> {
        Ok(matches!(self.peek()?, Token::Open))
    }

    fn expect_open(&mut self) -> FormatResult<()> {
        match self.next()? {
            Token::Open => Ok(()),
            Token::Eof => Err(FormatError::UnexpectedEof("x block")),
            _ => Err(FormatError::Malformed("x expected '{'")),
        }
    }

    fn next_string(&mut self, what: &'static str) -> FormatResult<String> {
        match self.next()? {
            Token::Quoted(text) => Ok(text),
            Token::Ident(text) => Ok(text.to_owned()),
            Token::Number(number) => Ok(format!("{number}")),
            Token::Eof => Err(FormatError::UnexpectedEof(what)),
            _ => Err(FormatError::Malformed(what)),
        }
    }

    fn skip_separators(&mut self) -> FormatResult<()> {
        while matches!(self.peek()?, Token::Semicolon | Token::Comma) {
            self.next()?;
        }
        Ok(())
    }

    fn next_u32(&mut self, what: &'static str) -> FormatResult<u32> {
        self.skip_separators()?;
        match self.next()? {
            Token::Number(number) => {
                if number < 0.0 || number.fract() != 0.0 || number > u32::MAX as f32 {
                    return Err(FormatError::InvalidValue {
                        context: what,
                        value: number as i64,
                    });
                }
                Ok(number as u32)
            }
            Token::Eof => Err(FormatError::UnexpectedEof(what)),
            _ => Err(FormatError::Malformed(what)),
        }
    }

    fn next_count(
        &mut self,
        max: usize,
        what: &'static str,
        element_bytes: usize,
    ) -> FormatResult<usize> {
        self.skip_separators()?;
        let count = self.next_u32(what)? as usize;
        if count > max {
            return Err(FormatError::CountLimitExceeded {
                what,
                count: count as u64,
                max,
            });
        }
        let needed = count
            .checked_mul(element_bytes)
            .ok_or(FormatError::SizeOverflow(what))?;
        self.ensure_remaining(needed, what)?;
        Ok(count)
    }

    fn next_f32(&mut self, what: &'static str) -> FormatResult<f32> {
        self.skip_separators()?;
        match self.next()? {
            Token::Number(number) => Ok(number),
            Token::Eof => Err(FormatError::UnexpectedEof(what)),
            _ => Err(FormatError::Malformed(what)),
        }
    }
}

/// Parses a text-format `.x` file.
pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<XModel> {
    let mut scanner = Scanner::new(bytes, limits);
    match scanner.next()? {
        Token::Ident("xof") => {}
        _ => return Err(FormatError::InvalidHeader),
    }
    let version = match scanner.next()? {
        Token::Ident(text) => text,
        _ => return Err(FormatError::InvalidHeader),
    };
    if version.contains("bin") || version.contains("zip") || version.contains("compress") {
        return Err(FormatError::Unsupported(
            "DirectX .x binary or compressed variant",
        ));
    }
    if !(version.starts_with("0302") || version.starts_with("0303")) || !version.ends_with("txt") {
        return Err(FormatError::Unsupported("DirectX .x version"));
    }
    // Float size token (0032/0064); tolerate anything numeric-looking.
    match scanner.next()? {
        Token::Ident(_) | Token::Number(_) => {}
        Token::Eof => return Err(FormatError::UnexpectedEof("x header")),
        _ => return Err(FormatError::InvalidHeader),
    }

    let mut model = XModel::default();
    loop {
        match scanner.next()? {
            Token::Eof => break,
            Token::Ident("Frame") => model
                .frames
                .push(parse_frame_body(&mut scanner, limits, 0)?),
            Token::Ident("Mesh") => model.meshes.push(parse_mesh_body(&mut scanner, limits, 0)?),
            Token::Ident(_) => skip_entry(&mut scanner, 0)?,
            Token::Open => skip_balanced(&mut scanner, 1)?,
            Token::Close => return Err(FormatError::Malformed("x unexpected '}'")),
            Token::Semicolon | Token::Comma => {}
            Token::Number(_) | Token::Quoted(_) => {
                return Err(FormatError::Malformed("x unexpected value"))
            }
        }
    }
    Ok(model)
}

fn parse_frame_body(
    scanner: &mut Scanner<'_>,
    limits: &Limits,
    depth: usize,
) -> FormatResult<XFrame> {
    if depth >= MAX_NESTING {
        return Err(FormatError::Malformed("x frame nesting too deep"));
    }
    let mut frame = XFrame::default();
    if !scanner.next_is_open()? {
        frame.name = scanner.next_string("x frame name")?;
    }
    scanner.expect_open()?;
    loop {
        match scanner.next()? {
            Token::Close => break,
            Token::Eof => return Err(FormatError::UnexpectedEof("x frame block")),
            Token::Ident("FrameTransformMatrix") => {
                frame.transform = parse_transform(scanner)?;
            }
            Token::Ident("Mesh") => frame
                .meshes
                .push(parse_mesh_body(scanner, limits, depth + 1)?),
            Token::Ident("Frame") => {
                frame
                    .children
                    .push(parse_frame_body(scanner, limits, depth + 1)?)
            }
            Token::Ident(_) => skip_entry(scanner, depth + 1)?,
            Token::Open => skip_balanced(scanner, depth + 1)?,
            Token::Semicolon | Token::Comma => {}
            Token::Number(_) | Token::Quoted(_) => {
                return Err(FormatError::Malformed("x unexpected frame value"))
            }
        }
    }
    Ok(frame)
}

fn parse_transform(scanner: &mut Scanner<'_>) -> FormatResult<[[f32; 4]; 4]> {
    scanner.expect_open()?;
    let mut values = [0.0_f32; 16];
    let mut count = 0;
    loop {
        match scanner.next()? {
            Token::Close => break,
            Token::Number(number) => {
                if count >= values.len() {
                    return Err(FormatError::Malformed("x transform too many values"));
                }
                values[count] = number;
                count += 1;
            }
            Token::Semicolon | Token::Comma => {}
            Token::Eof => return Err(FormatError::UnexpectedEof("x transform")),
            _ => return Err(FormatError::Malformed("x transform value")),
        }
    }
    if count != values.len() {
        return Err(FormatError::Malformed("x transform arity"));
    }
    Ok([
        [values[0], values[1], values[2], values[3]],
        [values[4], values[5], values[6], values[7]],
        [values[8], values[9], values[10], values[11]],
        [values[12], values[13], values[14], values[15]],
    ])
}

fn parse_mesh_body(
    scanner: &mut Scanner<'_>,
    limits: &Limits,
    depth: usize,
) -> FormatResult<XMesh> {
    if depth >= MAX_NESTING {
        return Err(FormatError::Malformed("x mesh nesting too deep"));
    }
    let mut mesh = XMesh::default();
    if !scanner.next_is_open()? {
        mesh.name = scanner.next_string("x mesh name")?;
    }
    scanner.expect_open()?;

    let vertex_count = scanner.next_count(limits.max_vertices, "x vertices", 12)?;
    mesh.vertices.reserve(vertex_count);
    for _ in 0..vertex_count {
        let vertex = [
            scanner.next_f32("x vertex")?,
            scanner.next_f32("x vertex")?,
            scanner.next_f32("x vertex")?,
        ];
        mesh.vertices.push(vertex);
    }

    let face_count = scanner.next_count(limits.max_indices, "x faces", 8)?;
    let index_count = scanner.next_count(limits.max_indices, "x face indices", 4)?;
    let mut used_indices = 0usize;
    mesh.faces.reserve(face_count);
    for _ in 0..face_count {
        let corners = scanner.next_u32("x face corners")? as usize;
        if corners < 3 {
            return Err(FormatError::Malformed("x face has fewer than 3 corners"));
        }
        used_indices = used_indices
            .checked_add(corners)
            .ok_or(FormatError::SizeOverflow("x face indices"))?;
        if used_indices > index_count {
            return Err(FormatError::Malformed("x face index count mismatch"));
        }
        let mut face = Vec::with_capacity(corners.min(16));
        for _ in 0..corners {
            let index = scanner.next_u32("x face index")?;
            if index as usize >= mesh.vertices.len() {
                return Err(FormatError::InvalidValue {
                    context: "x face index",
                    value: i64::from(index),
                });
            }
            face.push(index);
        }
        // Fan triangulation handles triangles, quads, and higher-order polygons.
        for i in 1..face.len() - 1 {
            mesh.faces.push([face[0], face[i], face[i + 1]]);
        }
    }
    if used_indices != index_count {
        return Err(FormatError::Malformed("x face index count mismatch"));
    }

    let mut skin = XSkin::default();
    loop {
        match scanner.next()? {
            Token::Close => break,
            Token::Eof => return Err(FormatError::UnexpectedEof("x mesh block")),
            Token::Ident("MeshNormals") => {
                let (normals, face_normals) = parse_normals(scanner, limits)?;
                mesh.normals = normals;
                mesh.face_normals = face_normals;
            }
            Token::Ident("MeshTextureCoords") => {
                mesh.texture_coords = parse_texture_coords(scanner, limits)?;
            }
            Token::Ident("MeshMaterialList") => {
                let (materials, face_materials) = parse_material_list(scanner, limits)?;
                mesh.materials = materials;
                mesh.face_materials = face_materials;
            }
            Token::Ident("XSkinMeshHeader") => {
                skin.header = Some(parse_skin_header(scanner)?);
            }
            Token::Ident("SkinWeights") => {
                skin.weights.push(parse_skin_weights(scanner, limits)?);
            }
            Token::Ident("TextureFilename") => {
                let name = parse_texture_filename(scanner)?;
                if let Some(material) = mesh.materials.last_mut() {
                    material.texture = Some(name);
                }
            }
            Token::Ident(_) => skip_entry(scanner, depth + 1)?,
            Token::Open => skip_balanced(scanner, depth + 1)?,
            Token::Semicolon | Token::Comma => {}
            Token::Number(_) | Token::Quoted(_) => {
                return Err(FormatError::Malformed("x unexpected mesh value"))
            }
        }
    }
    if !skin.weights.is_empty() || skin.header.is_some() {
        mesh.skin = Some(skin);
    }
    Ok(mesh)
}

fn parse_normals(scanner: &mut Scanner<'_>, limits: &Limits) -> FormatResult<MeshNormals> {
    scanner.expect_open()?;
    let count = scanner.next_count(limits.max_vertices, "x normals", 12)?;
    let mut normals = Vec::with_capacity(count);
    for _ in 0..count {
        normals.push([
            scanner.next_f32("x normal")?,
            scanner.next_f32("x normal")?,
            scanner.next_f32("x normal")?,
        ]);
    }
    let face_count = scanner.next_count(limits.max_indices, "x normal faces", 8)?;
    let index_count = scanner.next_count(limits.max_indices, "x normal indices", 4)?;
    let mut faces = Vec::with_capacity(face_count);
    let mut used = 0usize;
    for _ in 0..face_count {
        let corners = scanner.next_u32("x normal corners")? as usize;
        if corners < 3 {
            return Err(FormatError::Malformed("x normal face arity"));
        }
        used = used
            .checked_add(corners)
            .ok_or(FormatError::SizeOverflow("x normal indices"))?;
        if used > index_count {
            return Err(FormatError::Malformed("x normal index count mismatch"));
        }
        let mut face = Vec::with_capacity(corners.min(16));
        for _ in 0..corners {
            face.push(scanner.next_u32("x normal index")?);
        }
        for i in 1..face.len() - 1 {
            faces.push([face[0], face[i], face[i + 1]]);
        }
    }
    if used != index_count {
        return Err(FormatError::Malformed("x normal index count mismatch"));
    }
    expect_close(scanner, "x normals")?;
    Ok((normals, faces))
}

fn parse_texture_coords(scanner: &mut Scanner<'_>, limits: &Limits) -> FormatResult<Vec<[f32; 2]>> {
    scanner.expect_open()?;
    let count = scanner.next_count(limits.max_vertices, "x texture coords", 8)?;
    let mut coords = Vec::with_capacity(count);
    for _ in 0..count {
        coords.push([
            scanner.next_f32("x texture coord")?,
            scanner.next_f32("x texture coord")?,
        ]);
    }
    expect_close(scanner, "x texture coords")?;
    Ok(coords)
}

fn parse_material_list(
    scanner: &mut Scanner<'_>,
    limits: &Limits,
) -> FormatResult<(Vec<XMaterial>, Vec<u32>)> {
    scanner.expect_open()?;
    let material_count = scanner.next_count(limits.max_materials, "x materials", 1)?;
    let face_count = scanner.next_count(limits.max_indices, "x face materials", 4)?;
    let mut face_materials = Vec::with_capacity(face_count);
    for _ in 0..face_count {
        face_materials.push(scanner.next_u32("x face material")?);
    }
    let mut materials = Vec::with_capacity(material_count);
    loop {
        match scanner.next()? {
            Token::Close => break,
            Token::Eof => return Err(FormatError::UnexpectedEof("x material list")),
            Token::Ident("Material") => materials.push(parse_material(scanner)?),
            Token::Ident("TextureFilename") => {
                let name = parse_texture_filename(scanner)?;
                if let Some(material) = materials.last_mut() {
                    material.texture = Some(name);
                } else {
                    materials.push(XMaterial {
                        texture: Some(name),
                        ..XMaterial::default()
                    });
                }
            }
            Token::Ident(_) => skip_entry(scanner, 1)?,
            Token::Open => skip_balanced(scanner, 1)?,
            Token::Semicolon | Token::Comma => {}
            Token::Number(_) | Token::Quoted(_) => {
                return Err(FormatError::Malformed("x unexpected material value"))
            }
        }
    }
    if materials.len() > material_count {
        return Err(FormatError::Malformed("x material count mismatch"));
    }
    while materials.len() < material_count {
        materials.push(XMaterial::default());
    }
    if face_materials
        .iter()
        .any(|index| *index as usize >= materials.len())
    {
        return Err(FormatError::Malformed("x face material index"));
    }
    Ok((materials, face_materials))
}

fn parse_material(scanner: &mut Scanner<'_>) -> FormatResult<XMaterial> {
    scanner.expect_open()?;
    let mut numbers = [0.0_f32; 11];
    let mut count = 0;
    loop {
        match scanner.next()? {
            Token::Close => break,
            Token::Number(number) => {
                if count < numbers.len() {
                    numbers[count] = number;
                    count += 1;
                }
            }
            Token::Ident("TextureFilename") => {
                let name = parse_texture_filename(scanner)?;
                let mut material = material_from(&numbers, count)?;
                material.texture = Some(name);
                return finish_material(scanner, material);
            }
            Token::Semicolon | Token::Comma => {}
            Token::Eof => return Err(FormatError::UnexpectedEof("x material")),
            _ => return Err(FormatError::Malformed("x material value")),
        }
    }
    material_from(&numbers, count)
}

fn material_from(numbers: &[f32; 11], count: usize) -> FormatResult<XMaterial> {
    if count < 11 {
        return Err(FormatError::Malformed("x material arity"));
    }
    Ok(XMaterial {
        diffuse: [numbers[0], numbers[1], numbers[2], numbers[3]],
        power: numbers[4],
        specular: [numbers[5], numbers[6], numbers[7]],
        emissive: [numbers[8], numbers[9], numbers[10]],
        texture: None,
    })
}

fn finish_material(scanner: &mut Scanner<'_>, material: XMaterial) -> FormatResult<XMaterial> {
    loop {
        match scanner.next()? {
            Token::Close => return Ok(material),
            Token::Semicolon | Token::Comma => {}
            Token::Eof => return Err(FormatError::UnexpectedEof("x material")),
            _ => return Err(FormatError::Malformed("x material trailer")),
        }
    }
}

fn parse_texture_filename(scanner: &mut Scanner<'_>) -> FormatResult<String> {
    scanner.expect_open()?;
    let name = scanner.next_string("x texture filename")?;
    expect_close(scanner, "x texture filename")?;
    Ok(name)
}

fn parse_skin_header(scanner: &mut Scanner<'_>) -> FormatResult<XSkinHeader> {
    scanner.expect_open()?;
    let header = XSkinHeader {
        max_weights_per_vertex: scanner.next_u32("x skin header")?,
        max_weights_per_face: scanner.next_u32("x skin header")?,
        bone_count: scanner.next_u32("x skin header")?,
    };
    expect_close(scanner, "x skin header")?;
    Ok(header)
}

fn parse_skin_weights(scanner: &mut Scanner<'_>, limits: &Limits) -> FormatResult<XSkinWeights> {
    scanner.expect_open()?;
    let bone_name = scanner.next_string("x skin bone")?;
    let count = scanner.next_count(limits.max_bones, "x skin weights", 8)?;
    let mut weights = Vec::with_capacity(count);
    for _ in 0..count {
        let vertex = scanner.next_u32("x skin vertex")?;
        let weight = scanner.next_f32("x skin weight")?;
        if !(0.0..=1.0).contains(&weight) {
            return Err(FormatError::InvalidValue {
                context: "x skin weight",
                value: weight as i64,
            });
        }
        weights.push((vertex, weight));
    }
    expect_close(scanner, "x skin weights")?;
    Ok(XSkinWeights { bone_name, weights })
}

fn expect_close(scanner: &mut Scanner<'_>, what: &'static str) -> FormatResult<()> {
    scanner.skip_separators()?;
    match scanner.next()? {
        Token::Close => Ok(()),
        Token::Eof => Err(FormatError::UnexpectedEof(what)),
        _ => Err(FormatError::Malformed(what)),
    }
}

/// Skips one unknown named entry: either a `{ ... }` block or a `;`-statement.
fn skip_entry(scanner: &mut Scanner<'_>, depth: usize) -> FormatResult<()> {
    if depth >= MAX_NESTING {
        return Err(FormatError::Malformed("x nesting too deep"));
    }
    if scanner.next_is_open()? {
        return skip_balanced(scanner, depth + 1);
    }
    loop {
        match scanner.next()? {
            Token::Semicolon | Token::Close => return Ok(()),
            Token::Eof => return Err(FormatError::UnexpectedEof("x statement")),
            _ => {}
        }
    }
}

/// Skips a balanced `{ ... }` block that has already consumed its opening brace.
fn skip_balanced(scanner: &mut Scanner<'_>, depth: usize) -> FormatResult<()> {
    if depth > MAX_NESTING {
        return Err(FormatError::Malformed("x nesting too deep"));
    }
    loop {
        match scanner.next()? {
            Token::Close => return Ok(()),
            Token::Open => skip_balanced(scanner, depth + 1)?,
            Token::Eof => return Err(FormatError::UnexpectedEof("x block")),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_corpus_never_panics() {
        crate::malformed::hammer("x", sample_x().as_bytes(), &|bytes| {
            let _ = parse(bytes, &Limits::default());
        });
    }

    fn limits() -> Limits {
        Limits::default()
    }

    fn sample_x() -> &'static str {
        r#"xof 0303txt 0032
Frame Root {
  FrameTransformMatrix {
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 1.0, 0.0,
    2.0, 3.0, 4.0, 1.0;;
  }
  Mesh Body {
    5;
    0.0;0.0;0.0;,
    1.0;0.0;0.0;,
    1.0;1.0;0.0;,
    0.0;1.0;0.0;,
    2.0;2.0;0.0;;
    2;
    7;
    3;0,1,2;,
    4;0,1,2,3;;
    MeshNormals {
      5;
      0;0;1;,0;0;1;,0;0;1;,0;0;1;,0;0;1;;
      2;
      7;
      3;0,1,2;,
      4;0,1,2,3;;
    }
    MeshTextureCoords {
      5;
      0.0;0.0;,1.0;0.0;,1.0;1.0;,0.0;1.0;,0.5;0.5;;
    }
    MeshMaterialList {
      1;
      2;
      0,0;;
      Material {
        1.0;1.0;1.0;1.0;;
        8.0;
        0.0;0.0;0.0;;
        0.0;0.0;0.0;;
        TextureFilename { "tex.bmp"; }
      }
    }
    XSkinMeshHeader { 4; 8; 1; }
    SkinWeights {
      "Bone0";
      5;
      0;1.0;,1;0.8;,2;0.6;,3;0.4;,4;0.2;;
    }
  }
  Frame Child {
    FrameTransformMatrix { 1;0;0;0; 0;1;0;0; 0;0;1;0; 0;0;0;1;; }
  }
}
"#
    }

    #[test]
    fn parses_nested_frames_mesh_and_skin() {
        let model = parse(sample_x().as_bytes(), &limits()).unwrap();
        assert_eq!(model.frames.len(), 1);
        let root = &model.frames[0];
        assert_eq!(root.name, "Root");
        assert_eq!(root.transform[3], [2.0, 3.0, 4.0, 1.0]);
        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].name, "Child");
        assert_eq!(root.meshes.len(), 1);

        let mesh = &root.meshes[0];
        assert_eq!(mesh.name, "Body");
        assert_eq!(mesh.vertices.len(), 5);
        assert_eq!(mesh.faces.len(), 3);
        assert_eq!(mesh.faces[0], [0, 1, 2]);
        assert_eq!(mesh.faces[1], [0, 1, 2]);
        assert_eq!(mesh.faces[2], [0, 2, 3]);
        assert_eq!(mesh.normals.len(), 5);
        assert_eq!(mesh.face_normals.len(), 3);
        assert_eq!(mesh.texture_coords.len(), 5);
        assert_eq!(mesh.materials.len(), 1);
        assert_eq!(mesh.materials[0].power, 8.0);
        assert_eq!(mesh.materials[0].texture.as_deref(), Some("tex.bmp"));
        assert_eq!(mesh.face_materials, vec![0, 0]);
        let skin = mesh.skin.as_ref().unwrap();
        assert_eq!(skin.header.unwrap().bone_count, 1);
        assert_eq!(skin.weights.len(), 1);
        assert_eq!(skin.weights[0].bone_name, "Bone0");
        assert_eq!(skin.weights[0].weights.len(), 5);
    }

    #[test]
    fn accepts_header_only_and_comments() {
        let text = b"xof 0302txt 0064\n// comment\n# hash\n/* block */\n";
        let model = parse(text, &limits()).unwrap();
        assert!(model.frames.is_empty() && model.meshes.is_empty());
    }

    #[test]
    fn rejects_binary_and_compressed_headers() {
        assert!(matches!(
            parse(b"xof 0303bin 0032", &limits()),
            Err(FormatError::Unsupported(_))
        ));
        assert!(matches!(
            parse(b"xof 0303tzip 0032", &limits()),
            Err(FormatError::Unsupported(_))
        ));
        assert!(matches!(
            parse(b"not an x file", &limits()),
            Err(FormatError::InvalidHeader)
        ));
    }

    #[test]
    fn rejects_malformed_inputs_without_panicking() {
        let cases: &[&[u8]] = &[
            b"xof 0303txt 0032 Frame A {",
            b"xof 0303txt 0032 Frame A { Mesh M { -1; } }",
            b"xof 0303txt 0032 Frame A { Mesh M { 1; 0;0;0;; -2; 0; } }",
            b"xof 0303txt 0032 Frame A { Mesh M { 1; 0;0;0;; 1; 2; 3;0,1,2;; } }",
            b"xof 0303txt 0032 Frame A { Mesh M { 2; 0;0;0;,1;1;1;; 1; 3; 4;0,1,2,3;; } }",
            b"xof 0303txt 0032 Mesh M { 99999999; 0;0;0;; }",
            b"xof 0303txt 0032 SkinWeights { \"a; 1; 0;0.5;; }",
        ];
        for case in cases {
            assert!(parse(case, &limits()).is_err());
        }
    }
}

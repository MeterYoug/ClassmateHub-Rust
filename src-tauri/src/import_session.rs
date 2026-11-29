use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{Cursor, Read},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use calamine::{Data, DataRef, Dimensions, Reader, Xlsx};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{Manager, Runtime, State, WebviewWindow};
use uuid::Uuid;

use crate::{
    app_lock, database, localization, scores,
    spreadsheet::{
        score_subject_headers, student_snapshot, student_value, StudentImport, STUDENT_COLUMNS,
    },
    Database,
};

const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 512;
const MAX_ARCHIVE_UNCOMPRESSED: u64 = 48 * 1024 * 1024;
const MAX_SHARED_STRINGS_XML: u64 = 12 * 1024 * 1024;
const MAX_SHARED_STRING_ITEMS: usize = 200_000;
const MAX_STYLES_XML: u64 = 4 * 1024 * 1024;
const MAX_WORKSHEET_XML: u64 = 24 * 1024 * 1024;
const MAX_HEADER_ROW: u32 = 50;
const MAX_DATA_ROWS: u32 = 10_000;
const MAX_COLUMNS: u32 = 200;
const MAX_ERRORS: usize = 200;
const SESSION_TTL: Duration = Duration::from_secs(30 * 60);
const SESSION_EXPIRED: &str = "导入会话已失效，请重新选择文件";
const PREVIEW_EXPIRED: &str = "预检已失效，请重新预检";
const ARCHIVE_BUDGET_EXCEEDED: &str = "工作簿解压内容超过大小限制";

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Students,
    Scores,
}

#[derive(Clone, Copy)]
enum Target {
    Students(i64),
    Scores { class_id: i64, exam_id: i64 },
}

impl Target {
    fn new(mode: Mode, class_id: i64, exam_id: Option<i64>) -> Result<Self, String> {
        match mode {
            Mode::Students if exam_id.is_none() => Ok(Self::Students(class_id)),
            Mode::Scores => Ok(Self::Scores {
                class_id,
                exam_id: exam_id.ok_or("请选择考试")?,
            }),
            _ => Err("导入目标无效".into()),
        }
    }

    fn exam(self, db: &Connection) -> Result<Option<scores::Exam>, String> {
        match self {
            Self::Students(_) => Ok(None),
            Self::Scores { class_id, exam_id } => scores::exams(db, class_id)?
                .into_iter()
                .find(|exam| exam.id == exam_id)
                .map(Some)
                .ok_or_else(|| "考试不存在".into()),
        }
    }
}

#[derive(Default)]
pub struct ImportSessions(Mutex<SessionState>);

#[derive(Default)]
struct SessionState {
    generation: u64,
    current: Option<Session>,
}

struct Session {
    token: String,
    touched: Instant,
    target: Target,
    file_name: String,
    bytes: Vec<u8>,
    sheets: Vec<String>,
    cached_sheet: Option<(usize, Arc<Sheet>)>,
    preview_revision: u64,
    preview: Option<Pending>,
}

impl ImportSessions {
    fn state(&self) -> Result<MutexGuard<'_, SessionState>, String> {
        self.0.lock().map_err(error)
    }

    pub(crate) fn clear(&self) {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.generation = state.generation.wrapping_add(1);
        state.current = None;
    }

    fn begin_open(&self) -> Result<u64, String> {
        let mut state = self.state()?;
        state.generation = state.generation.wrapping_add(1);
        Ok(state.generation)
    }

    fn select_file(&self, generation: u64) -> Result<(), String> {
        let mut state = self.state()?;
        if state.generation != generation {
            return Err(SESSION_EXPIRED.into());
        }
        state.current = None;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn has_fixture(&self, token: &str) -> bool {
        self.state().unwrap().session(token).is_ok()
    }

    fn replace(&self, generation: u64, session: Session) -> Result<(), String> {
        let mut state = self.state()?;
        if state.generation != generation {
            return Err(SESSION_EXPIRED.into());
        }
        state.current = Some(session);
        Ok(())
    }
}

impl SessionState {
    fn session(&mut self, token: &str) -> Result<&mut Session, String> {
        if self
            .current
            .as_ref()
            .is_some_and(|session| session.touched.elapsed() >= SESSION_TTL)
        {
            self.current = None;
        }
        let session = self
            .current
            .as_mut()
            .filter(|session| session.token == token)
            .ok_or(SESSION_EXPIRED)?;
        session.touched = Instant::now();
        Ok(session)
    }
}

#[derive(Serialize)]
struct SheetOption {
    index: usize,
    name: String,
}

#[derive(Serialize)]
pub struct Opened {
    session_token: String,
    file_name: String,
    sheets: Vec<SheetOption>,
    sheet_index: usize,
    header_row: u32,
    auto_template_matched: bool,
}

struct Sheet {
    name: String,
    rows: BTreeMap<u32, BTreeMap<u32, Data>>,
    bounds: Dimensions,
    merges: Vec<Dimensions>,
}

fn column_letter(mut column: u32) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'A' + (column % 26) as u8));
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    letters.into_iter().rev().collect()
}

fn address(row: u32, column: u32) -> String {
    format!("{}{row}", column_letter(column))
}

fn check_bounds(name: &str, bounds: Dimensions) -> Result<(), String> {
    if bounds.end.0 >= MAX_HEADER_ROW + MAX_DATA_ROWS
        || bounds.end.1.saturating_sub(bounds.start.1) >= MAX_COLUMNS
    {
        return Err(format!("工作表「{name}」超过 10000 行或 200 列"));
    }
    Ok(())
}

impl Sheet {
    fn probe(book: &mut Xlsx<Cursor<&[u8]>>, name: &str) -> Result<Self, String> {
        let mut reader = book.worksheet_cells_reader(name).map_err(error)?;
        let mut bounds = reader.dimensions();
        check_bounds(name, bounds)?;
        let mut rows: BTreeMap<u32, BTreeMap<u32, Data>> = BTreeMap::new();
        while let Some(cell) = reader.next_cell().map_err(error)? {
            let (row, column) = cell.get_position();
            if row >= MAX_HEADER_ROW {
                break;
            }
            let value = cell.get_value();
            if *value != DataRef::Empty {
                bounds.start.1 = bounds.start.1.min(column);
                bounds.end.1 = bounds.end.1.max(column);
                check_bounds(name, bounds)?;
                let text = match value {
                    DataRef::String(text) => Some(text.as_str()),
                    DataRef::SharedString(text) => Some(*text),
                    _ => None,
                };
                if let Some(text) = text {
                    if text.len() <= 120 {
                        rows.entry(row + 1)
                            .or_default()
                            .insert(column, Data::String(text.to_string()));
                    }
                }
            }
        }
        Ok(Self {
            name: name.into(),
            rows,
            bounds,
            merges: Vec::new(),
        })
    }

    fn load(book: &mut Xlsx<Cursor<&[u8]>>, name: &str) -> Result<Self, String> {
        // Stream absolute cell coordinates before any dense allocation.
        let read_error = |_| format!("无法读取工作表「{name}」");
        let mut reader = book.worksheet_cells_reader(name).map_err(read_error)?;
        check_bounds(name, reader.dimensions())?;
        let mut rows: BTreeMap<u32, BTreeMap<u32, Data>> = BTreeMap::new();
        let mut bounds: Option<Dimensions> = None;
        let mut text_bytes = 0usize;
        while let Some(cell) = reader.next_cell().map_err(read_error)? {
            let pos = cell.get_position();
            let value = cell.get_value();
            if *value == DataRef::Empty {
                continue;
            }
            let limits = bounds.get_or_insert(Dimensions {
                start: pos,
                end: pos,
            });
            limits.start.0 = limits.start.0.min(pos.0);
            limits.start.1 = limits.start.1.min(pos.1);
            limits.end.0 = limits.end.0.max(pos.0);
            limits.end.1 = limits.end.1.max(pos.1);
            check_bounds(name, *limits)?;
            text_bytes += match value {
                DataRef::String(text) => text.len(),
                DataRef::SharedString(text) => text.len(),
                _ => 0,
            };
            if text_bytes > 32 * 1024 * 1024 {
                return Err(format!("工作表「{name}」文本内容过大"));
            }
            rows.entry(pos.0 + 1)
                .or_default()
                .insert(pos.1, value.clone().into());
        }
        drop(reader);
        let bounds = bounds.ok_or_else(|| format!("工作表「{name}」为空"))?;
        let merges = book.merge_cells_by_sheet_name(name).map_err(read_error)?;
        Ok(Self {
            name: name.into(),
            rows,
            bounds,
            merges,
        })
    }

    fn validate_header(&self, header: u32) -> Result<(), String> {
        if !(1..=MAX_HEADER_ROW).contains(&header) || header > self.bounds.end.0 + 1 {
            return Err(format!(
                "工作表「{}」的表头行无效，请填写 1 至 50 内的实际行号",
                self.name
            ));
        }
        if self.bounds.end.0 + 1 - header > MAX_DATA_ROWS {
            return Err(format!("工作表「{}」超过 10000 行或 200 列", self.name));
        }
        Ok(())
    }

    fn cell(&self, row: u32, column: u32) -> &Data {
        self.rows
            .get(&row)
            .and_then(|values| values.get(&column))
            .unwrap_or(&Data::Empty)
    }

    fn columns(&self) -> std::ops::RangeInclusive<u32> {
        self.bounds.start.1..=self.bounds.end.1
    }

    fn identity(&self, row: u32, column: u32) -> String {
        format!("{}!{}", self.name, address(row, column))
    }
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(value) => value.trim().into(),
        value => value.to_string(),
    }
}

fn sample_text(cell: &Data) -> String {
    cell_text(cell).chars().take(120).collect()
}

fn u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn check_sst_start_tag(tag: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(tag).map_err(|_| "无法读取 .xlsx 工作簿")?;
    let trimmed = text.trim_start();
    let name_end = trimmed
        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
        .unwrap_or(trimmed.len());
    let name = &trimmed[..name_end];
    let local = name.rsplit(':').next().unwrap_or(name);
    if local != "sst" {
        return Ok(());
    }
    let mut rest = &trimmed[name_end..];
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() || rest.starts_with('/') || rest.starts_with('>') {
            break;
        }
        let Some(eq) = rest.find('=') else {
            break;
        };
        let attr = rest[..eq].trim();
        let after_eq = rest[eq + 1..].trim_start();
        let Some(quote) = after_eq.chars().next().filter(|&c| c == '"' || c == '\'') else {
            break;
        };
        let after_quote = &after_eq[quote.len_utf8()..];
        let Some(end) = after_quote.find(quote) else {
            break;
        };
        let value = after_quote[..end].trim();
        let attr_local = attr.rsplit(':').next().unwrap_or(attr);
        if attr_local == "uniqueCount" {
            let count = value
                .parse::<usize>()
                .map_err(|_| ARCHIVE_BUDGET_EXCEEDED.to_string())?;
            if count > MAX_SHARED_STRING_ITEMS {
                return Err(ARCHIVE_BUDGET_EXCEEDED.into());
            }
        }
        rest = &after_quote[end + quote.len_utf8()..];
    }
    Ok(())
}

// Streamingly verify actual decompressed size and inspect `<sst uniqueCount>` before calamine reserves memory.
fn inspect_zip_stream(
    mut reader: impl Read,
    limit: u64,
    check_shared_strings: bool,
) -> Result<u64, String> {
    let mut buffer = [0u8; 8192];
    let mut total = 0u64;
    let mut xml_head = Vec::new();
    let mut sst_checked = !check_shared_strings;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|_| "无法读取 .xlsx 工作簿")?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > limit {
            return Err(ARCHIVE_BUDGET_EXCEEDED.into());
        }
        if !sst_checked {
            let chunk = &buffer[..read];
            let take = (65_536usize).saturating_sub(xml_head.len()).min(chunk.len());
            xml_head.extend_from_slice(&chunk[..take]);
            let mut pos = 0;
            while pos < xml_head.len() {
                let Some(rel) = xml_head[pos..].iter().position(|&b| b == b'<') else {
                    break;
                };
                let start = pos + rel + 1;
                if start >= xml_head.len() {
                    break;
                }
                if xml_head[start] == b'?' {
                    if let Some(end) = xml_head[start..].windows(2).position(|w| w == b"?>") {
                        pos = start + end + 2;
                        continue;
                    }
                    break;
                }
                if xml_head[start..].starts_with(b"!--") {
                    if let Some(end) = xml_head[start + 3..].windows(3).position(|w| w == b"-->") {
                        pos = start + 3 + end + 3;
                        continue;
                    }
                    break;
                }
                if xml_head[start] == b'!' {
                    if let Some(end) = xml_head[start..].iter().position(|&b| b == b'>') {
                        pos = start + end + 1;
                        continue;
                    }
                    break;
                }
                if let Some(end) = xml_head[start..].iter().position(|&b| b == b'>') {
                    check_sst_start_tag(&xml_head[start..start + end])?;
                    sst_checked = true;
                    break;
                }
                break;
            }
            if !sst_checked && xml_head.len() >= 65_536 {
                return Err(ARCHIVE_BUDGET_EXCEEDED.into());
            }
        }
    }
    Ok(total)
}

// Inspect the ZIP central directory and stream-verify compressed entries before calamine allocates.
pub(crate) fn check_xlsx_archive(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err("文件超过 10 MB".into());
    }
    let invalid = || "无法读取 .xlsx 工作簿".to_string();
    if bytes.len() < 22 {
        return Err(invalid());
    }
    let search_start = bytes.len().saturating_sub(22 + u16::MAX as usize);
    let mut eocd = None;
    for pos in (search_start..=bytes.len() - 22).rev() {
        if bytes.get(pos..pos + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            let comment_len = u16_le(bytes, pos + 20).ok_or_else(invalid)? as usize;
            if pos + 22 + comment_len == bytes.len() {
                eocd = Some(pos);
                break;
            }
        }
    }
    let eocd = eocd.ok_or_else(invalid)?;
    let total_entries = u16_le(bytes, eocd + 10).ok_or_else(invalid)?;
    let cd_size = u32_le(bytes, eocd + 12).ok_or_else(invalid)?;
    let cd_offset = u32_le(bytes, eocd + 16).ok_or_else(invalid)?;
    if total_entries == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
        return Err(ARCHIVE_BUDGET_EXCEEDED.into());
    }
    if total_entries as usize > MAX_ZIP_ENTRIES {
        return Err(ARCHIVE_BUDGET_EXCEEDED.into());
    }
    let cd_start = cd_offset as usize;
    let cd_end = cd_start.checked_add(cd_size as usize).ok_or_else(invalid)?;
    if cd_end > eocd {
        return Err(invalid());
    }
    let mut cursor = cd_start;
    let mut total_uncompressed = 0u64;
    let mut actual_total = 0u64;
    for _ in 0..total_entries {
        if cursor + 46 > cd_end || bytes.get(cursor..cursor + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err(invalid());
        }
        let flags = u16_le(bytes, cursor + 8).ok_or_else(invalid)?;
        let method = u16_le(bytes, cursor + 10).ok_or_else(invalid)?;
        let compressed = u32_le(bytes, cursor + 20).ok_or_else(invalid)?;
        let uncompressed = u32_le(bytes, cursor + 24).ok_or_else(invalid)?;
        let name_len = u16_le(bytes, cursor + 28).ok_or_else(invalid)? as usize;
        let extra_len = u16_le(bytes, cursor + 30).ok_or_else(invalid)? as usize;
        let comment_len = u16_le(bytes, cursor + 32).ok_or_else(invalid)? as usize;
        let local_offset = u32_le(bytes, cursor + 42).ok_or_else(invalid)?;
        if compressed == u32::MAX || uncompressed == u32::MAX || local_offset == u32::MAX {
            return Err(ARCHIVE_BUDGET_EXCEEDED.into());
        }
        let name_end = cursor + 46 + name_len;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|value| value.checked_add(comment_len))
            .ok_or_else(invalid)?;
        if next_cursor > cd_end {
            return Err(invalid());
        }
        let local = local_offset as usize;
        if local + 30 > bytes.len()
            || bytes.get(local..local + 4) != Some(&[0x50, 0x4b, 0x03, 0x04])
            || (compressed as usize) > bytes.len()
        {
            return Err(invalid());
        }
        let local_name_len = u16_le(bytes, local + 26).ok_or_else(invalid)? as usize;
        let local_extra_len = u16_le(bytes, local + 28).ok_or_else(invalid)? as usize;
        let data_start = local
            .checked_add(30)
            .and_then(|v| v.checked_add(local_name_len))
            .and_then(|v| v.checked_add(local_extra_len))
            .ok_or_else(invalid)?;
        let data_end = data_start
            .checked_add(compressed as usize)
            .ok_or_else(invalid)?;
        if data_end > cd_start {
            return Err(invalid());
        }
        if flags & 0x08 == 0 {
            let local_compressed = u32_le(bytes, local + 18).ok_or_else(invalid)?;
            let local_uncompressed = u32_le(bytes, local + 22).ok_or_else(invalid)?;
            if local_compressed != compressed || local_uncompressed != uncompressed {
                return Err(invalid());
            }
        }
        let size = u64::from(uncompressed);
        total_uncompressed = total_uncompressed.saturating_add(size);
        if total_uncompressed > MAX_ARCHIVE_UNCOMPRESSED {
            return Err(ARCHIVE_BUDGET_EXCEEDED.into());
        }
        let raw_name = String::from_utf8_lossy(&bytes[cursor + 46..name_end]);
        let normalized = raw_name
            .trim_start_matches('/')
            .replace('\\', "/")
            .to_ascii_lowercase();
        let is_shared_strings = normalized.ends_with("sharedstrings.xml");
        let is_styles = normalized.ends_with("styles.xml");
        let is_worksheet =
            (normalized.starts_with("xl/worksheets/") || normalized.contains("/worksheets/"))
                && normalized.ends_with(".xml");
        let entry_limit = if is_shared_strings {
            MAX_SHARED_STRINGS_XML
        } else if is_styles {
            MAX_STYLES_XML
        } else if is_worksheet {
            MAX_WORKSHEET_XML
        } else {
            MAX_ARCHIVE_UNCOMPRESSED
        };
        if size > entry_limit {
            return Err(ARCHIVE_BUDGET_EXCEEDED.into());
        }
        let remaining = MAX_ARCHIVE_UNCOMPRESSED.saturating_sub(actual_total);
        let limit = entry_limit.min(remaining);
        let payload = &bytes[data_start..data_end];
        let actual = match method {
            0 => inspect_zip_stream(Cursor::new(payload), limit, is_shared_strings)?,
            8 => inspect_zip_stream(
                flate2::read::DeflateDecoder::new(Cursor::new(payload)),
                limit,
                is_shared_strings,
            )?,
            _ => return Err(invalid()),
        };
        actual_total = actual_total.saturating_add(actual);
        if actual_total > MAX_ARCHIVE_UNCOMPRESSED {
            return Err(ARCHIVE_BUDGET_EXCEEDED.into());
        }
        cursor = next_cursor;
    }
    Ok(())
}

fn read_book(bytes: &[u8]) -> Result<Xlsx<Cursor<&[u8]>>, String> {
    check_xlsx_archive(bytes)?;
    Xlsx::new(Cursor::new(bytes)).map_err(|_| "无法读取 .xlsx 工作簿".into())
}

pub(crate) fn read_first_sheet_rows(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let mut workbook = read_book(bytes)?;
    let first = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or("工作簿没有工作表")?;
    let sheet = Sheet::load(&mut workbook, &first)?;
    let height = sheet.bounds.end.0.saturating_sub(sheet.bounds.start.0) + 1;
    let width = sheet.bounds.end.1.saturating_sub(sheet.bounds.start.1) + 1;
    if height > MAX_DATA_ROWS + 1 || width > MAX_COLUMNS {
        return Err("表格超过 10000 行或 200 列".into());
    }
    let first_row = sheet.bounds.start.0 + 1;
    let last_row = sheet.bounds.end.0 + 1;
    let first_col = sheet.bounds.start.1;
    let mut rows = Vec::with_capacity(height as usize);
    for row_number in first_row..=last_row {
        let relative = (row_number - first_row) as usize;
        if relative >= 1 {
            let cell = sheet.cell(row_number, first_col);
            if !matches!(cell, Data::String(_) | Data::Empty) {
                return Err(format!("第 {} 行：学号必须为文本格式", relative + 1));
            }
        }
        rows.push(
            sheet
                .columns()
                .map(|column| cell_text(sheet.cell(row_number, column)))
                .collect(),
        );
    }
    Ok(rows)
}

fn header_fields(exam: Option<&scores::Exam>) -> HashMap<String, String> {
    let mut fields = HashMap::from([
        ("学号".into(), "student_no".into()),
        ("姓名".into(), "name".into()),
        ("学生姓名".into(), "name".into()),
        ("备注".into(), "remark".into()),
    ]);
    if let Some(exam) = exam {
        for (subject, title) in exam
            .subjects
            .iter()
            .zip(score_subject_headers(&exam.subjects))
        {
            fields.insert(title, format!("subject:{}", subject.id));
        }
    } else {
        fields.extend(
            STUDENT_COLUMNS
                .iter()
                .map(|(label, field)| ((*label).into(), (*field).into())),
        );
    }
    fields
}

fn ignored_header(exam: Option<&scores::Exam>, name: &str) -> bool {
    exam.is_some() && matches!(name, "总分" | "班级排名" | "排名" | "成绩等级" | "等级")
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Mapping {
    col_index: u32,
    field: String,
}

fn suggestions(sheet: &Sheet, header: u32, exam: Option<&scores::Exam>) -> (Vec<Mapping>, bool) {
    let fields = header_fields(exam);
    let titles: Vec<_> = sheet
        .columns()
        .map(|column| (column, cell_text(sheet.cell(header, column))))
        .collect();
    let mut title_counts = HashMap::new();
    let mut field_counts = HashMap::new();
    for (_, title) in &titles {
        *title_counts.entry(title.as_str()).or_insert(0) += 1;
        if let Some(field) = fields.get(title) {
            *field_counts.entry(field.as_str()).or_insert(0) += 1;
        }
    }
    let mut known_columns = true;
    let mut mappings = Vec::new();
    for (column, title) in &titles {
        match fields.get(title) {
            Some(field) if field_counts[field.as_str()] == 1 => {
                mappings.push(Mapping {
                    col_index: *column,
                    field: field.clone(),
                });
            }
            None if ignored_header(exam, title) && title_counts[title.as_str()] == 1 => {}
            _ => known_columns = false,
        }
    }
    if let Some(exam) = exam {
        // A reserved name without its escaped subject header is ambiguous in legacy files.
        for (subject, title) in exam
            .subjects
            .iter()
            .zip(score_subject_headers(&exam.subjects))
        {
            if subject.name != title
                && title_counts.contains_key(subject.name.as_str())
                && !title_counts.contains_key(title.as_str())
            {
                known_columns = false;
            }
        }
    }
    let has = |field: &str| mappings.iter().any(|mapping| mapping.field == field);
    let required = has("student_no")
        && if exam.is_some() {
            mappings
                .iter()
                .any(|mapping| mapping.field.starts_with("subject:"))
        } else {
            has("name")
        };
    let first_number = sheet.bounds.start.1 == 0
        && mappings
            .iter()
            .any(|mapping| mapping.col_index == 0 && mapping.field == "student_no");
    (mappings, known_columns && required && first_number)
}

fn open_import_bytes(
    target: Target,
    exam: Option<&scores::Exam>,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<(Session, Opened), String> {
    let mut book = read_book(&bytes)?;
    let sheets = book.sheet_names();
    let first = sheets.first().ok_or("工作簿没有工作表")?;
    let mut header_row = 1;
    let auto_template_matched = Sheet::probe(&mut book, first).ok().is_some_and(|sheet| {
        let (_, matched) = suggestions(&sheet, 1, exam);
        if !matched {
            let fields = header_fields(exam);
            header_row = sheet
                .rows
                .range(1..=MAX_HEADER_ROW)
                .find_map(|(&row, cells)| {
                    cells
                        .values()
                        .any(|value| {
                            fields
                                .get(&cell_text(value))
                                .is_some_and(|field| field == "student_no")
                        })
                        .then_some(row)
                })
                .unwrap_or_else(|| (sheet.bounds.start.0 + 1).min(MAX_HEADER_ROW));
        }
        matched && sheets.len() == 1
    });
    let token = Uuid::new_v4().to_string();
    let opened = Opened {
        session_token: token.clone(),
        file_name: file_name.clone(),
        sheets: sheets
            .iter()
            .enumerate()
            .map(|(index, name)| SheetOption {
                index,
                name: name.clone(),
            })
            .collect(),
        sheet_index: 0,
        header_row,
        auto_template_matched,
    };
    Ok((
        Session {
            token,
            touched: Instant::now(),
            target,
            file_name,
            bytes,
            sheets,
            cached_sheet: None,
            preview_revision: 0,
            preview: None,
        },
        opened,
    ))
}

impl Session {
    fn invalidate_preview(&mut self) -> u64 {
        self.preview = None;
        self.preview_revision = self.preview_revision.wrapping_add(1);
        self.preview_revision
    }

    fn sheet(&mut self, index: usize) -> Result<Arc<Sheet>, String> {
        if let Some((_, sheet)) = self.cached_sheet.as_ref().filter(|(key, _)| *key == index) {
            return Ok(Arc::clone(sheet));
        }
        let name = self.sheets.get(index).ok_or("工作表不存在")?;
        let mut workbook = read_book(&self.bytes)?;
        let sheet = Arc::new(Sheet::load(&mut workbook, name)?);
        self.cached_sheet = Some((index, Arc::clone(&sheet)));
        Ok(sheet)
    }
}

#[derive(Serialize)]
struct Column {
    col_index: u32,
    col_letter: String,
    header: String,
    sample_values: Vec<String>,
}

#[derive(Serialize)]
struct SampleRow {
    row_number: u32,
    values: Vec<String>,
}

#[derive(Serialize)]
pub struct Inspected {
    file_name: String,
    sheet_name: String,
    header_row: u32,
    columns: Vec<Column>,
    sample_rows: Vec<SampleRow>,
    suggested_mappings: Vec<Mapping>,
    template_compatible: bool,
}

fn inspect(
    sheet: &Sheet,
    header_row: u32,
    exam: Option<&scores::Exam>,
    file_name: String,
) -> Result<Inspected, String> {
    sheet.validate_header(header_row)?;
    let sample_rows: Vec<_> = sheet
        .rows
        .range((header_row + 1)..)
        .take(20)
        .map(|(&row_number, _)| SampleRow {
            row_number,
            values: sheet
                .columns()
                .map(|column| sample_text(sheet.cell(row_number, column)))
                .collect(),
        })
        .collect();
    let columns = sheet
        .columns()
        .enumerate()
        .map(|(offset, col_index)| Column {
            col_index,
            col_letter: column_letter(col_index),
            header: sample_text(sheet.cell(header_row, col_index)),
            sample_values: sample_rows
                .iter()
                .map(|row| row.values[offset].clone())
                .filter(|value| !value.is_empty())
                .take(3)
                .collect(),
        })
        .collect();
    let (suggested_mappings, template_compatible) = suggestions(sheet, header_row, exam);
    Ok(Inspected {
        file_name,
        sheet_name: sheet.name.clone(),
        header_row,
        columns,
        sample_rows,
        suggested_mappings,
        template_compatible,
    })
}

#[derive(Default, Serialize)]
struct ImportStats {
    students: usize,
    affected_students: usize,
    additions: usize,
    replacements: usize,
    clears: usize,
    remark_changes: usize,
}

#[derive(Serialize)]
struct ImportError {
    coordinate: String,
    message: String,
}

#[derive(Default, Serialize)]
pub struct Preview {
    preview_token: Option<String>,
    errors: Vec<ImportError>,
    total_errors: usize,
    stats: ImportStats,
}

impl Preview {
    fn report(&mut self, coordinate: String, message: impl Into<String>) {
        self.total_errors += 1;
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(ImportError {
                coordinate,
                message: message.into(),
            });
        }
    }
}

enum Changes {
    Students(Vec<StudentImport>),
    Scores {
        values: Vec<scores::ScoreInput>,
        remarks: Vec<scores::ScoreRemark>,
    },
}

struct Pending {
    token: String,
    snapshot: String,
    student_snapshot: Option<String>,
    changes: Changes,
    update_existing: bool,
    affected_students: usize,
}

fn validate_mappings<'a>(
    sheet: &Sheet,
    header: u32,
    mappings: &'a [Mapping],
    exam: Option<&scores::Exam>,
    preview: &mut Preview,
) -> HashMap<&'a str, u32> {
    let mut fields = HashMap::new();
    if mappings.len() > MAX_COLUMNS as usize {
        preview.report(
            sheet.identity(header, *sheet.columns().start()),
            "列映射不能超过 200 项",
        );
        return fields;
    }
    let mut columns = HashSet::new();
    let allowed: HashSet<_> = header_fields(exam).into_values().collect();
    for mapping in mappings.iter().filter(|mapping| !mapping.field.is_empty()) {
        let coordinate = sheet.identity(header, mapping.col_index);
        if !sheet.columns().contains(&mapping.col_index) || !allowed.contains(&mapping.field) {
            preview.report(coordinate, "列映射无效");
        } else if !columns.insert(mapping.col_index)
            || fields
                .insert(mapping.field.as_str(), mapping.col_index)
                .is_some()
        {
            preview.report(coordinate, "同一列或目标字段只能映射一次");
        }
    }
    let coordinate = sheet.identity(header, *sheet.columns().start());
    if !fields.contains_key("student_no") {
        preview.report(coordinate.clone(), "必须映射学号列");
    }
    if exam.is_some() {
        if !fields.keys().any(|field| field.starts_with("subject:")) {
            preview.report(coordinate, "至少需要一个考试科目列");
        }
    } else if !fields.contains_key("name") {
        preview.report(coordinate, "缺少学生姓名列");
    }
    for merge in &sheet.merges {
        if merge.end.0 + 1 >= header
            && columns
                .iter()
                .any(|column| (merge.start.1..=merge.end.1).contains(column))
        {
            let start = sheet.identity(merge.start.0 + 1, merge.start.1);
            let end = address(merge.end.0 + 1, merge.end.1);
            preview.report(
                format!("{start}:{end}"),
                "已映射的表头或数据区包含合并单元格",
            );
        }
    }
    fields
}

fn mapped_rows<'a>(
    sheet: &'a Sheet,
    header: u32,
    fields: &HashMap<&str, u32>,
    preview: &mut Preview,
) -> Vec<(u32, &'a str)> {
    let column = fields["student_no"];
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for (&row, cells) in sheet.rows.range((header + 1)..) {
        if !fields.values().any(|column| {
            cells
                .get(column)
                .is_some_and(|value| !cell_text(value).is_empty())
        }) {
            continue;
        }
        let coordinate = sheet.identity(row, column);
        match sheet.cell(row, column) {
            Data::String(number) if !number.trim().is_empty() => {
                let number = number.trim();
                if seen.insert(number) {
                    rows.push((row, number));
                } else {
                    preview.report(coordinate, "学号重复");
                }
            }
            Data::String(_) | Data::Empty => preview.report(coordinate, "学号不能为空"),
            _ => preview.report(coordinate, "学号必须使用 Excel 文本格式"),
        }
    }
    if rows.is_empty() && preview.total_errors == 0 {
        preview.report(sheet.identity(header, column), "没有可导入的数据");
    }
    rows
}

fn preview_students(
    db: &Connection,
    class_id: i64,
    sheet: &Sheet,
    rows: Vec<(u32, &str)>,
    fields: &HashMap<&str, u32>,
    update_existing: bool,
    preview: &mut Preview,
) -> Result<Changes, String> {
    let records = database::list(db, "students", Some(class_id))?;
    let existing: HashSet<_> = records
        .iter()
        .filter(|row| row["active"] == 1)
        .filter_map(|row| row["student_no"].as_str())
        .collect();
    let mut students = Vec::new();
    for (row, number) in rows {
        if existing.contains(number) {
            preview.stats.affected_students += 1;
            if !update_existing {
                preview.report(
                    sheet.identity(row, fields["student_no"]),
                    "学号已存在，请启用更新已有学生",
                );
            }
        }
        if cell_text(sheet.cell(row, fields["name"])).is_empty() {
            preview.report(sheet.identity(row, fields["name"]), "姓名不能为空");
        }
        let mut student = StudentImport::new();
        for &(_, field) in STUDENT_COLUMNS {
            let Some(&column) = fields.get(field) else {
                continue;
            };
            let value = cell_text(sheet.cell(row, column));
            if !value.is_empty() {
                match student_value(field, &value) {
                    Ok(value) => {
                        student.insert(field.into(), value);
                    }
                    Err(error) => preview.report(sheet.identity(row, column), error),
                }
            }
        }
        students.push(student);
    }
    preview.stats.students = students.len();
    Ok(Changes::Students(students))
}

fn already_scored(row: &scores::ScoreRow) -> bool {
    !row.details.is_empty() || !row.remark.is_empty()
}

fn preview_scores(
    db: &Connection,
    exam: &scores::Exam,
    sheet: &Sheet,
    header_row: u32,
    rows: Vec<(u32, &str)>,
    fields: &HashMap<&str, u32>,
    update_existing: bool,
    preview: &mut Preview,
) -> Result<Changes, String> {
    let records = scores::score_rows(db, exam.id)?;
    let existing: HashMap<_, _> = records
        .iter()
        .filter(|row| row.active)
        .map(|row| (row.student_no.as_str(), row))
        .collect();
    let mut values = Vec::new();
    let mut remarks = Vec::new();
    for (row, number) in rows {
        let coordinate = sheet.identity(row, fields["student_no"]);
        let Some(&student) = existing.get(number) else {
            preview.report(coordinate, "学号不存在或学生已停用");
            continue;
        };
        if let Some(&column) = fields.get("name") {
            let name = cell_text(sheet.cell(row, column));
            if !name.is_empty() && name != student.name {
                preview.report(sheet.identity(row, column), "学号与姓名不匹配");
            }
        }
        let mut writes = false;
        for subject in &exam.subjects {
            let Some(&column) = fields.get(format!("subject:{}", subject.id).as_str()) else {
                continue;
            };
            let value = cell_text(sheet.cell(row, column));
            if value.is_empty() {
                continue;
            }
            if let Err(error) = scores::parse_score(&value, subject.full_score) {
                preview.report(sheet.identity(row, column), error);
                continue;
            }
            writes = true;
            if value == "清空" {
                preview.stats.clears += 1;
            } else if student
                .details
                .iter()
                .any(|detail| detail.subject_id == subject.id)
            {
                preview.stats.replacements += 1;
            } else {
                preview.stats.additions += 1;
            }
            values.push(scores::ScoreInput {
                student_id: student.student_id,
                subject_id: subject.id,
                value,
            });
        }
        if let Some(&column) = fields.get("remark") {
            let remark = cell_text(sheet.cell(row, column));
            if remark.chars().count() > 500 {
                preview.report(sheet.identity(row, column), "成绩备注不能超过 500 个字符");
            } else if !remark.is_empty() && remark != student.remark {
                writes = true;
                preview.stats.remark_changes += 1;
                remarks.push(scores::ScoreRemark {
                    student_id: student.student_id,
                    remark,
                });
            }
        }
        if writes {
            preview.stats.students += 1;
            if already_scored(student) {
                preview.stats.affected_students += 1;
                if !update_existing {
                    preview.report(coordinate, "该学生已有成绩或备注，请启用覆盖已有成绩");
                }
            }
        }
    }
    if values.is_empty() && remarks.is_empty() && preview.total_errors == 0 {
        preview.report(
            sheet.identity(header_row, fields["student_no"]),
            "没有可导入的数据",
        );
    }
    Ok(Changes::Scores { values, remarks })
}

fn preview_session(
    db: &mut Connection,
    session: &mut Session,
    sheet: &Sheet,
    header_row: u32,
    mappings: &[Mapping],
    update_existing: bool,
) -> Result<Preview, String> {
    let tx = db.transaction().map_err(error)?;
    let exam = session.target.exam(&tx)?;
    let mut preview = Preview::default();
    let fields = validate_mappings(sheet, header_row, mappings, exam.as_ref(), &mut preview);
    if preview.total_errors > 0 {
        return Ok(preview);
    }
    let rows = mapped_rows(sheet, header_row, &fields, &mut preview);
    let (changes, snapshot, student_state) = match session.target {
        Target::Students(class_id) => (
            preview_students(
                &tx,
                class_id,
                sheet,
                rows,
                &fields,
                update_existing,
                &mut preview,
            )?,
            student_snapshot(&tx, class_id)?,
            None,
        ),
        Target::Scores { class_id, exam_id } => (
            preview_scores(
                &tx,
                exam.as_ref().unwrap(),
                sheet,
                header_row,
                rows,
                &fields,
                update_existing,
                &mut preview,
            )?,
            scores::snapshot(&tx, exam_id)?,
            Some(student_snapshot(&tx, class_id)?),
        ),
    };
    if preview.total_errors == 0 {
        let token = Uuid::new_v4().to_string();
        preview.preview_token = Some(token.clone());
        session.preview = Some(Pending {
            token,
            snapshot,
            student_snapshot: student_state,
            changes,
            update_existing,
            affected_students: preview.stats.affected_students,
        });
    }
    Ok(preview)
}

fn commit_session(db: &mut Connection, session: &mut Session, token: &str) -> Result<(), String> {
    if !session
        .preview
        .as_ref()
        .is_some_and(|pending| pending.token == token)
    {
        return Err(PREVIEW_EXPIRED.into());
    }
    let pending = session.preview.take().unwrap();
    match (session.target, pending.changes) {
        (Target::Students(class_id), Changes::Students(students)) => {
            crate::spreadsheet::save_students(
                db,
                class_id,
                students,
                pending.snapshot,
                pending.update_existing,
            )
        }
        (Target::Scores { class_id, exam_id }, Changes::Scores { values, remarks }) => {
            session.target.exam(db)?;
            if Some(student_snapshot(db, class_id)?) != pending.student_snapshot {
                return Err("考试或学生成绩已变化，请重新预检".into());
            }
            if !pending.update_existing && pending.affected_students != 0 {
                return Err("该学生已有成绩或备注，请启用覆盖已有成绩".into());
            }
            // The existing writer compares the exam and all score rows in its write
            // transaction before applying any changes and recalculating ranks.
            scores::save_score_changes(db, exam_id, values, remarks, Some(pending.snapshot))
        }
        _ => Err(PREVIEW_EXPIRED.into()),
    }
}

#[tauri::command]
pub async fn open_import_workbook<R: Runtime>(
    window: WebviewWindow<R>,
    mode: Mode,
    class_id: i64,
    exam_id: Option<i64>,
    locale: Option<String>,
) -> Result<Option<Opened>, String> {
    let target = Target::new(mode, class_id, exam_id)?;
    let app = window.app_handle().clone();
    let generation = app_lock::with_unlocked(&app, || app.state::<ImportSessions>().begin_open())?;
    tauri::async_runtime::spawn_blocking(move || {
        let title = localization::dialog_text(locale.as_deref(), "选择 Excel 文件");
        let Some(path) = rfd::FileDialog::new()
            .set_parent(&window)
            .set_title(title)
            .add_filter("Excel (.xlsx)", &["xlsx"])
            .pick_file()
        else {
            return Ok(None);
        };
        app_lock::with_unlocked(&app, || {
            app.state::<ImportSessions>().select_file(generation)
        })?;
        if !path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("xlsx"))
        {
            return Err("请选择 .xlsx 文件".into());
        }
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|file| file.take(MAX_FILE_BYTES as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| "无法读取所选 Excel 文件")?;
        let database = app.state::<Database>();
        let exam = target.exam(&*database.connection()?)?;
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (session, opened) = open_import_bytes(target, exam.as_ref(), name, bytes)?;
        app_lock::with_unlocked(&app, || {
            app.state::<ImportSessions>().replace(generation, session)
        })?;
        Ok(Some(opened))
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub fn inspect_import_sheet<R: Runtime>(
    app: tauri::AppHandle<R>,
    database: State<'_, Database>,
    sessions: State<'_, ImportSessions>,
    session_token: String,
    sheet_index: usize,
    header_row: u32,
) -> Result<Inspected, String> {
    let sheet = {
        let mut state = sessions.state()?;
        let session = state.session(&session_token)?;
        session.invalidate_preview();
        session.sheet(sheet_index)?
    };
    sheet.validate_header(header_row)?;
    let db = database.connection()?;
    app_lock::with_unlocked(&app, || {
        let mut state = sessions.state()?;
        let session = state.session(&session_token)?;
        let exam = session.target.exam(&db)?;
        inspect(&sheet, header_row, exam.as_ref(), session.file_name.clone())
    })
}

#[tauri::command]
pub fn preview_mapped_import<R: Runtime>(
    app: tauri::AppHandle<R>,
    database: State<'_, Database>,
    sessions: State<'_, ImportSessions>,
    session_token: String,
    sheet_index: usize,
    header_row: u32,
    mappings: Vec<Mapping>,
    update_existing: bool,
) -> Result<Preview, String> {
    let (sheet, revision) = {
        let mut state = sessions.state()?;
        let session = state.session(&session_token)?;
        let revision = session.invalidate_preview();
        (session.sheet(sheet_index)?, revision)
    };
    sheet.validate_header(header_row)?;
    let mut db = database.connection()?;
    app_lock::with_unlocked(&app, || {
        let mut state = sessions.state()?;
        let session = state.session(&session_token)?;
        if session.preview_revision != revision {
            return Err(PREVIEW_EXPIRED.into());
        }
        preview_session(
            &mut db,
            session,
            &sheet,
            header_row,
            &mappings,
            update_existing,
        )
    })
}

#[tauri::command]
pub fn commit_mapped_import<R: Runtime>(
    app: tauri::AppHandle<R>,
    database: State<'_, Database>,
    sessions: State<'_, ImportSessions>,
    session_token: String,
    preview_token: String,
) -> Result<(), String> {
    let mut db = database.connection()?;
    app_lock::with_unlocked(&app, || {
        let mut state = sessions.state()?;
        commit_session(&mut db, state.session(&session_token)?, &preview_token)
    })
}

#[tauri::command]
pub fn discard_import_session(
    sessions: State<'_, ImportSessions>,
    session_token: String,
) -> Result<(), String> {
    let mut state = sessions.state()?;
    if state
        .current
        .as_ref()
        .is_some_and(|session| session.token == session_token)
    {
        state.current = None;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn stage_fixture(sessions: &ImportSessions, class_id: i64, bytes: Vec<u8>) -> String {
    let (session, opened) = open_import_bytes(
        Target::Students(class_id),
        None,
        "fixture.xlsx".into(),
        bytes,
    )
    .unwrap();
    sessions
        .replace(sessions.begin_open().unwrap(), session)
        .unwrap();
    opened.session_token
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_xlsxwriter::{Format, Workbook};

    fn fixture_db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        database::initialize(&mut db).unwrap();
        db.execute_batch("INSERT INTO seat_class(id,name,school_stage,grade,term) VALUES (1,'班级','','',''),(2,'二班','','','');
            INSERT INTO seat_student(id,class_id,student_no,name,gender) VALUES (1,1,'0012','甲','女'),(2,1,'1E03','乙','男');
            INSERT INTO seat_exam(id,class_id,name) VALUES(1,1,'考试');
            INSERT INTO seat_exam_subject(id,exam_id,name,full_score) VALUES (10,1,'数学',10000),(11,1,'语文',10000);").unwrap();
        db
    }

    fn mappings(columns: &[(u32, &str)]) -> Vec<Mapping> {
        columns
            .iter()
            .map(|&(col_index, field)| Mapping {
                col_index,
                field: field.into(),
            })
            .collect()
    }

    fn preview(
        db: &mut Connection,
        session: &mut Session,
        index: usize,
        header: u32,
        mappings: &[Mapping],
        overwrite: bool,
    ) -> Preview {
        session.invalidate_preview();
        let sheet = session.sheet(index).unwrap();
        sheet.validate_header(header).unwrap();
        preview_session(db, session, &sheet, header, mappings, overwrite).unwrap()
    }

    #[test]
    fn listing_sheets_leaves_sparse_and_wide_sheets_unread_until_selected() {
        let mut book = Workbook::new();
        book.add_worksheet()
            .set_name("正常表")
            .unwrap()
            .write_string(0, 0, "学号")
            .unwrap()
            .write_string(0, 1, "姓名")
            .unwrap();
        book.add_worksheet()
            .set_name("远端")
            .unwrap()
            .write_string(0, 0, "学号")
            .unwrap()
            .write_number(1_048_575, 16_383, 1)
            .unwrap();
        book.add_worksheet()
            .set_name("超宽")
            .unwrap()
            .write_string(0, 0, "学号")
            .unwrap()
            .write_number(0, 200, 1)
            .unwrap();
        book.add_worksheet()
            .set_name("超长")
            .unwrap()
            .write_string(0, 0, "学号")
            .unwrap()
            .write_number(10_001, 0, 1)
            .unwrap();
        let bytes = book.save_to_buffer().unwrap();
        let (mut session, opened) =
            open_import_bytes(Target::Students(1), None, "data.xlsx".into(), bytes).unwrap();
        assert_eq!(opened.sheets.len(), 4);
        assert!(!opened.auto_template_matched);
        assert!(session.cached_sheet.is_none());
        assert_eq!(session.sheet(0).unwrap().name, "正常表");
        for (index, name) in [(1, "远端"), (2, "超宽")] {
            assert!(session.sheet(index).err().unwrap().contains(name));
        }
        let long = session.sheet(3).unwrap();
        assert!(long.validate_header(1).unwrap_err().contains("10000"));
        assert!(long.validate_header(51).is_err());
        assert!(read_book(&vec![0; MAX_FILE_BYTES + 1])
            .err()
            .unwrap()
            .contains("10 MB"));
    }

    #[test]
    fn uses_actual_headers_and_coordinates_and_preserves_text_student_numbers() {
        let mut db = fixture_db();
        let mut book = Workbook::new();
        book.add_worksheet().write_string(0, 0, "说明").unwrap();
        let page = book.add_worksheet().set_name("Sheet2").unwrap();
        let number_format = Format::new().set_num_format("0000");
        page.merge_range(0, 3, 0, 5, "标题", &Format::new())
            .unwrap();
        page.write_string(4, 3, "学号")
            .unwrap()
            .write_string(4, 4, "姓名")
            .unwrap()
            .write_string(4, 5, "性别")
            .unwrap()
            .write_string(4, 6, "忽略")
            .unwrap()
            .write_string(5, 3, "0012")
            .unwrap()
            .write_string(5, 4, "甲更新")
            .unwrap()
            .write_number_with_format(6, 3, 12, &number_format)
            .unwrap()
            .write_string(6, 4, "数字")
            .unwrap()
            .write_string(7, 6, "忽略这一行")
            .unwrap()
            .write_string(8, 3, "1E03")
            .unwrap()
            .write_string(8, 4, "乙更新")
            .unwrap()
            .write_string(9, 4, "缺学号")
            .unwrap();
        let (mut session, opened) = open_import_bytes(
            Target::Students(1),
            None,
            "data.xlsx".into(),
            book.save_to_buffer().unwrap(),
        )
        .unwrap();
        assert!(!opened.auto_template_matched);
        let sheet = session.sheet(1).unwrap();
        let inspected = inspect(&sheet, 5, None, "data.xlsx".into()).unwrap();
        assert_eq!(
            (
                inspected.columns[0].col_index,
                inspected.columns[0].col_letter.as_str()
            ),
            (3, "D")
        );
        assert_eq!(inspected.sample_rows[0].row_number, 6);
        let mappings = mappings(&[(3, "student_no"), (4, "name"), (5, "gender")]);
        let result = preview(&mut db, &mut session, 1, 5, &mappings, true);
        assert_eq!(
            result
                .errors
                .iter()
                .map(|row| row.coordinate.as_str())
                .collect::<Vec<_>>(),
            ["Sheet2!D7", "Sheet2!D10"]
        );
        assert!(result.preview_token.is_none());
        assert!(commit_session(&mut db, &mut session, "invalid").is_err());
        assert_eq!(
            db.query_row("SELECT name FROM seat_student WHERE id=1", [], |row| row
                .get::<_, String>(
                0
            ))
            .unwrap(),
            "甲"
        );

        let page = book.worksheets_mut().get_mut(1).unwrap();
        page.write_string(6, 3, "0007")
            .unwrap()
            .write_string(9, 3, "0008")
            .unwrap();
        let (mut session, _) = open_import_bytes(
            Target::Students(1),
            None,
            "data.xlsx".into(),
            book.save_to_buffer().unwrap(),
        )
        .unwrap();
        let result = preview(&mut db, &mut session, 1, 5, &mappings, true);
        assert_eq!(result.total_errors, 0);
        commit_session(
            &mut db,
            &mut session,
            result.preview_token.as_deref().unwrap(),
        )
        .unwrap();
        let rows = database::list(&db, "students", Some(1)).unwrap();
        assert_eq!(
            rows.iter().find(|row| row["student_no"] == "0012").unwrap()["gender"],
            "女"
        );
        assert_eq!(
            rows.iter().find(|row| row["student_no"] == "1E03").unwrap()["name"],
            "乙更新"
        );
        assert!(rows.iter().any(|row| row["student_no"] == "0007"));
    }

    #[test]
    fn rejects_mapped_merges_and_caps_the_number_of_reported_errors() {
        let mut db = fixture_db();
        let mut book = Workbook::new();
        let sheet = book.add_worksheet().set_name("资料").unwrap();
        sheet
            .write_string(0, 3, "学号")
            .unwrap()
            .write_string(0, 4, "姓名")
            .unwrap();
        sheet
            .merge_range(4, 3, 6, 3, "0012", &Format::new())
            .unwrap();
        let map = mappings(&[(3, "student_no"), (4, "name")]);
        let (mut session, _) = open_import_bytes(
            Target::Students(1),
            None,
            "data.xlsx".into(),
            book.save_to_buffer().unwrap(),
        )
        .unwrap();
        let result = preview(&mut db, &mut session, 0, 1, &map, true);
        assert_eq!(result.errors[0].coordinate, "资料!D5:D7");

        let mut book = Workbook::new();
        let sheet = book.add_worksheet();
        sheet
            .write_string(0, 0, "学号")
            .unwrap()
            .write_string(0, 1, "姓名")
            .unwrap();
        for row in 1..=235 {
            sheet.write_number(row, 0, row).unwrap();
        }
        let (mut session, opened) = open_import_bytes(
            Target::Students(1),
            None,
            "data.xlsx".into(),
            book.save_to_buffer().unwrap(),
        )
        .unwrap();
        assert!(opened.auto_template_matched);
        let result = preview(
            &mut db,
            &mut session,
            0,
            1,
            &mappings(&[(0, "student_no"), (1, "name")]),
            false,
        );
        assert_eq!((result.total_errors, result.errors.len()), (235, 200));
        assert!(result.preview_token.is_none());
    }

    #[test]
    fn binds_duplicate_score_columns_by_id_and_protects_remark_only_students() {
        let mut db = fixture_db();
        scores::save_score_changes(
            &mut db,
            1,
            vec![],
            vec![scores::ScoreRemark {
                student_id: 1,
                remark: "仅备注".into(),
            }],
            None,
        )
        .unwrap();
        let target = Target::Scores {
            class_id: 1,
            exam_id: 1,
        };
        assert!(Target::Scores {
            class_id: 2,
            exam_id: 1
        }
        .exam(&db)
        .is_err());
        let mut book = Workbook::new();
        book.add_worksheet()
            .write_string(0, 0, "学号")
            .unwrap()
            .write_string(0, 1, "成绩")
            .unwrap()
            .write_string(0, 2, "成绩")
            .unwrap()
            .write_string(0, 3, "总分")
            .unwrap()
            .write_string(1, 0, "0012")
            .unwrap()
            .write_number(1, 1, 80)
            .unwrap()
            .write_number(1, 2, 92)
            .unwrap()
            .write_number(1, 3, 999)
            .unwrap();
        let exam = target.exam(&db).unwrap().unwrap();
        let (mut session, opened) = open_import_bytes(
            target,
            Some(&exam),
            "scores.xlsx".into(),
            book.save_to_buffer().unwrap(),
        )
        .unwrap();
        assert!(!opened.auto_template_matched);
        let map = mappings(&[(0, "student_no"), (1, "subject:10"), (2, "subject:11")]);
        let denied = preview(&mut db, &mut session, 0, 1, &map, false);
        assert_eq!(
            (
                denied.stats.affected_students,
                denied.stats.additions,
                denied.total_errors
            ),
            (1, 2, 1)
        );
        assert_eq!(denied.errors[0].coordinate, "Sheet1!A2");
        assert!(scores::score_rows(&db, 1)
            .unwrap()
            .iter()
            .all(|row| row.details.is_empty()));
        let previous = preview(&mut db, &mut session, 0, 1, &map, true)
            .preview_token
            .unwrap();
        let latest = preview(&mut db, &mut session, 0, 1, &map, true)
            .preview_token
            .unwrap();
        assert!(commit_session(&mut db, &mut session, &previous).is_err());
        db.execute(
            "UPDATE seat_exam_subject SET full_score=9900 WHERE id=10",
            [],
        )
        .unwrap();
        assert!(commit_session(&mut db, &mut session, &latest).is_err());
        assert!(commit_session(&mut db, &mut session, &latest).is_err());
        let latest = preview(&mut db, &mut session, 0, 1, &map, true)
            .preview_token
            .unwrap();
        db.execute("UPDATE seat_student SET discipline='关注' WHERE id=1", [])
            .unwrap();
        assert!(commit_session(&mut db, &mut session, &latest).is_err());
        let latest = preview(&mut db, &mut session, 0, 1, &map, true)
            .preview_token
            .unwrap();
        commit_session(&mut db, &mut session, &latest).unwrap();
        assert!(commit_session(&mut db, &mut session, &latest).is_err());
        let row = scores::score_rows(&db, 1)
            .unwrap()
            .into_iter()
            .find(|row| row.student_id == 1)
            .unwrap();
        assert_eq!(row.total_score, Some(17200));
        assert_eq!(row.total_rank, Some(1));
        assert_eq!(row.remark, "仅备注");
    }

    #[test]
    fn replacement_discards_previous_tokens_and_in_flight_native_opens() {
        let sessions = ImportSessions::default();
        let token = stage_fixture(
            &sessions,
            1,
            crate::spreadsheet::student_template().unwrap(),
        );
        let generation = sessions.begin_open().unwrap();
        sessions.clear();
        let (late, _) = open_import_bytes(
            Target::Students(1),
            None,
            "late.xlsx".into(),
            crate::spreadsheet::student_template().unwrap(),
        )
        .unwrap();
        assert!(sessions.replace(generation, late).is_err());
        assert!(sessions.state().unwrap().session(&token).is_err());
    }

    fn fake_zip_with_declared_size(entry_name: &str, declared_uncompressed: u32) -> Vec<u8> {
        let name = entry_name.as_bytes();
        let mut out = Vec::new();
        // Local file header
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // compressed
        out.extend_from_slice(&declared_uncompressed.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        let cd_offset = out.len() as u32;
        // Central directory header
        out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // compressed
        out.extend_from_slice(&declared_uncompressed.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        out.extend_from_slice(name);
        let cd_size = out.len() as u32 - cd_offset;
        // EOCD
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn rejects_oversized_uncompressed_archive_and_sparse_legacy_cells_before_allocation() {
        let shared_strings_bomb =
            fake_zip_with_declared_size("xl/sharedStrings.xml", (MAX_SHARED_STRINGS_XML + 1) as u32);
        assert_eq!(
            open_import_bytes(Target::Students(1), None, "bomb.xlsx".into(), shared_strings_bomb.clone())
                .err()
                .unwrap(),
            ARCHIVE_BUDGET_EXCEEDED
        );
        let db = fixture_db();
        assert_eq!(
            crate::spreadsheet::student_preview(&db, 1, shared_strings_bomb, false)
                .err()
                .unwrap(),
            ARCHIVE_BUDGET_EXCEEDED
        );

        let mut sparse = Workbook::new();
        let sheet = sparse.add_worksheet();
        sheet.write_string(0, 0, "学号").unwrap();
        sheet.write_string(0, 1, "姓名").unwrap();
        sheet.write_string(50_000, 300, "远端稀疏").unwrap();
        let sparse_bytes = sparse.save_to_buffer().unwrap();
        assert!(crate::spreadsheet::student_preview(&db, 1, sparse_bytes, false).is_err());

        // A tiny compressed workbook with an inflated `<sst uniqueCount>` must be rejected before calamine reserves.
        let mut stored_entries: Vec<(&str, &[u8])> = vec![
            (
                "xl/sharedStrings.xml",
                br#"<?xml version="1.0" encoding="UTF-8"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="4294967295"><si><t>0012</t></si></sst>"#,
            ),
        ];
        let build_stored_zip = |entries: &[(&str, &[u8])]| {
            let mut body = Vec::new();
            let mut central = Vec::new();
            for &(name, data) in entries {
                let offset = body.len() as u32;
                let name_bytes = name.as_bytes();
                body.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
                body.extend_from_slice(&20u16.to_le_bytes());
                body.extend_from_slice(&0u16.to_le_bytes());
                body.extend_from_slice(&0u16.to_le_bytes()); // stored
                body.extend_from_slice(&0u32.to_le_bytes());
                body.extend_from_slice(&0u32.to_le_bytes());
                body.extend_from_slice(&(data.len() as u32).to_le_bytes());
                body.extend_from_slice(&(data.len() as u32).to_le_bytes());
                body.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
                body.extend_from_slice(&0u16.to_le_bytes());
                body.extend_from_slice(name_bytes);
                body.extend_from_slice(data);

                central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
                central.extend_from_slice(&20u16.to_le_bytes());
                central.extend_from_slice(&20u16.to_le_bytes());
                central.extend_from_slice(&0u16.to_le_bytes());
                central.extend_from_slice(&0u16.to_le_bytes()); // stored
                central.extend_from_slice(&0u32.to_le_bytes());
                central.extend_from_slice(&0u32.to_le_bytes());
                central.extend_from_slice(&(data.len() as u32).to_le_bytes());
                central.extend_from_slice(&(data.len() as u32).to_le_bytes());
                central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
                central.extend_from_slice(&0u16.to_le_bytes());
                central.extend_from_slice(&0u16.to_le_bytes());
                central.extend_from_slice(&0u16.to_le_bytes());
                central.extend_from_slice(&0u16.to_le_bytes());
                central.extend_from_slice(&0u32.to_le_bytes());
                central.extend_from_slice(&offset.to_le_bytes());
                central.extend_from_slice(name_bytes);
            }
            let cd_offset = body.len() as u32;
            let cd_size = central.len() as u32;
            body.extend_from_slice(&central);
            body.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            body.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            body.extend_from_slice(&cd_size.to_le_bytes());
            body.extend_from_slice(&cd_offset.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body
        };
        let inflated_sst = build_stored_zip(&stored_entries);
        assert_eq!(
            open_import_bytes(Target::Students(1), None, "sst.xlsx".into(), inflated_sst.clone())
                .err()
                .unwrap(),
            ARCHIVE_BUDGET_EXCEEDED
        );
        assert_eq!(
            crate::spreadsheet::student_preview(&db, 1, inflated_sst.clone(), false)
                .err()
                .unwrap(),
            ARCHIVE_BUDGET_EXCEEDED
        );
        assert_eq!(
            crate::spreadsheet::score_preview(&db, 1, inflated_sst)
                .err()
                .unwrap(),
            ARCHIVE_BUDGET_EXCEEDED
        );

        stored_entries[0] = (
            "custom/sharedStrings.xml",
            br#"<?xml version="1.0"?><!-- lead --><x:sst uniqueCount='99999999'></x:sst>"#,
        );
        let namespaced_sst = build_stored_zip(&stored_entries);
        assert_eq!(
            open_import_bytes(Target::Students(1), None, "ns.xlsx".into(), namespaced_sst)
                .err()
                .unwrap(),
            ARCHIVE_BUDGET_EXCEEDED
        );
    }
}

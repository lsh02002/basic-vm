use std::collections::BTreeMap;
use std::fs::{ self, File, OpenOptions };
use std::io::{ self, BufRead, BufReader, BufWriter, Seek, Write };
use std::path::{ Path, PathBuf };

pub enum FileHandle {
    Input(BufReader<File>),

    Output {
        writer: BufWriter<File>,
        column: usize,
    },
}

struct FileEntry {
    path: PathBuf,
    handle: FileHandle,
}

#[derive(Default)]
pub struct FileTable {
    handles: BTreeMap<u8, FileEntry>,
}

fn io_error(error: io::Error) -> String {
    let message = match error.kind() {
        io::ErrorKind::NotFound => "File not found",
        io::ErrorKind::PermissionDenied => "Permission denied",
        io::ErrorKind::AlreadyExists => "File already exists",
        io::ErrorKind::InvalidInput => "Bad file name",

        _ => "Device I/O error",
    };

    format!("{message}: {error}")
}

pub fn file_number(n: f64) -> Result<u8, String> {
    if !n.is_finite() || n.fract() != 0.0 || !(1.0..=255.0).contains(&n) {
        return Err("Bad file number".into());
    }

    Ok(n as u8)
}

fn peek_byte(reader: &mut BufReader<File>) -> Result<Option<u8>, String> {
    Ok(reader.fill_buf().map_err(io_error)?.first().copied())
}

fn take_byte(reader: &mut BufReader<File>) -> Result<Option<u8>, String> {
    let byte = peek_byte(reader)?;

    if byte.is_some() {
        reader.consume(1);
    }

    Ok(byte)
}

fn consume_separator(reader: &mut BufReader<File>) -> Result<(), String> {
    match peek_byte(reader)? {
        Some(b'\r') => {
            reader.consume(1);

            if peek_byte(reader)? == Some(b'\n') {
                reader.consume(1);
            }
        }

        Some(b',' | b'\n') => {
            reader.consume(1);
        }

        _ => {}
    }

    Ok(())
}

fn wildcard_match(pattern: &str, name: &str) -> bool {
    let pattern = if pattern == "*.*" { "*" } else { pattern };

    let pattern = pattern.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    let chars: Vec<char> = name.chars().collect();

    let mut dp = vec![false; chars.len() + 1];

    dp[0] = true;

    for p in pattern.chars() {
        if p == '*' {
            for index in 1..=chars.len() {
                dp[index] |= dp[index - 1];
            }
        } else {
            for index in (1..=chars.len()).rev() {
                dp[index] = dp[index - 1] && (p == '?' || p == chars[index - 1]);
            }

            dp[0] = false;
        }
    }

    dp[chars.len()]
}

impl FileTable {
    fn ensure_closed(&self, path: &Path) -> Result<(), String> {
        if let Ok(canonical) = path.canonicalize() {
            if self.handles.values().any(|entry| entry.path == canonical) {
                return Err("File already open".into());
            }
        }

        Ok(())
    }

    pub fn open(&mut self, path: &str, number: u8, mode: usize) -> Result<(), String> {
        if self.handles.contains_key(&number) {
            return Err("File already open".into());
        }

        if path.is_empty() || path.contains('\0') {
            return Err("Bad file name".into());
        }

        let path = Path::new(path);

        self.ensure_closed(path)?;

        let handle = match mode {
            // INPUT
            0 => {
                let file = File::open(path).map_err(io_error)?;

                FileHandle::Input(BufReader::new(file))
            }

            // OUTPUT
            1 => {
                let file = OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(path)
                    .map_err(io_error)?;

                FileHandle::Output {
                    writer: BufWriter::new(file),
                    column: 0,
                }
            }

            // APPEND
            2 => {
                let file = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(path)
                    .map_err(io_error)?;

                FileHandle::Output {
                    writer: BufWriter::new(file),
                    column: 0,
                }
            }

            _ => {
                return Err("Bad file mode".into());
            }
        };

        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());

        self.handles.insert(number, FileEntry {
            path,
            handle,
        });

        Ok(())
    }

    pub fn close(&mut self, number: u8) -> Result<(), String> {
        let entry = self.handles.get_mut(&number).ok_or("Bad file number")?;

        if let FileHandle::Output { writer, .. } = &mut entry.handle {
            writer.flush().map_err(io_error)?;
        }

        self.handles.remove(&number);

        Ok(())
    }

    pub fn close_all(&mut self) -> Result<(), String> {
        for entry in self.handles.values_mut() {
            if let FileHandle::Output { writer, .. } = &mut entry.handle {
                writer.flush().map_err(io_error)?;
            }
        }

        self.handles.clear();

        Ok(())
    }

    pub fn write_text(&mut self, number: u8, text: &str) -> Result<(), String> {
        let entry = self.handles.get_mut(&number).ok_or("Bad file number")?;

        match &mut entry.handle {
            FileHandle::Output { writer, column } => {
                writer.write_all(text.as_bytes()).map_err(io_error)?;

                for ch in text.chars() {
                    match ch {
                        '\r' | '\n' => {
                            *column = 0;
                        }

                        '\t' => {
                            *column += 8 - (*column % 8);
                        }

                        _ => {
                            *column += 1;
                        }
                    }
                }

                Ok(())
            }

            _ => Err("Bad file mode".into()),
        }
    }

    pub fn column(&self, number: u8) -> Result<usize, String> {
        let entry = self.handles.get(&number).ok_or("Bad file number")?;

        match &entry.handle {
            FileHandle::Output { column, .. } => { Ok(*column) }

            _ => Err("Bad file mode".into()),
        }
    }

    pub fn print_zone(&mut self, number: u8) -> Result<(), String> {
        let column = self.column(number)?;

        let spaces = 14 - (column % 14);

        self.write_text(number, &" ".repeat(spaces))
    }

    pub fn newline(&mut self, number: u8) -> Result<(), String> {
        self.write_text(number, "\r\n")
    }

    fn reader(&mut self, number: u8) -> Result<&mut BufReader<File>, String> {
        let entry = self.handles.get_mut(&number).ok_or("Bad file number")?;

        match &mut entry.handle {
            FileHandle::Input(reader) => Ok(reader),

            _ => Err("Bad file mode".into()),
        }
    }

    pub fn read_line(&mut self, number: u8) -> Result<String, String> {
        let reader = self.reader(number)?;

        let mut bytes = Vec::new();

        let count = reader.read_until(b'\n', &mut bytes).map_err(io_error)?;

        if count == 0 {
            return Err("Input past end".into());
        }

        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }

        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }

        String::from_utf8(bytes).map_err(|_| "Invalid file text encoding".into())
    }

    pub fn read_field(&mut self, number: u8) -> Result<String, String> {
        let reader = self.reader(number)?;

        // 앞쪽 공백과 빈 줄 건너뛰기
        while matches!(peek_byte(reader)?, Some(b' ' | b'\t' | b'\r' | b'\n')) {
            reader.consume(1);
        }

        let first = peek_byte(reader)?.ok_or("Input past end")?;
        let mut bytes = Vec::new();

        if first == b'"' {
            // 따옴표로 둘러싸인 문자열
            reader.consume(1);

            loop {
                match take_byte(reader)? {
                    Some(b'"') => {
                        if peek_byte(reader)? == Some(b'"') {
                            reader.consume(1);

                            bytes.push(b'"');
                        } else {
                            break;
                        }
                    }

                    Some(byte) => bytes.push(byte),

                    None => {
                        return Err("unterminated file string".into());
                    }
                }
            }

            while matches!(peek_byte(reader)?, Some(b' ' | b'\t')) {
                reader.consume(1);
            }

            if !matches!(peek_byte(reader)?, None | Some(b',' | b'\r' | b'\n')) {
                return Err("invalid file record separator".into());
            }

            consume_separator(reader)?;

            String::from_utf8(bytes).map_err(|_| { "Invalid file text encoding".into() })
        } else {
            // 일반 숫자 또는 문자열 읽기
            while let Some(byte) = peek_byte(reader)? {
                if matches!(byte, b',' | b'\r' | b'\n') {
                    break;
                }

                bytes.push(byte);

                reader.consume(1);
            }

            consume_separator(reader)?;

            let text = String::from_utf8(bytes).map_err(|_| "Invalid file text encoding")?;

            Ok(text.trim_end().to_string())
        }
    }

    pub fn eof(&mut self, number: u8) -> Result<bool, String> {
        let reader = self.reader(number)?;

        Ok(reader.fill_buf().map_err(io_error)?.is_empty())
    }

    pub fn lof(&mut self, number: u8) -> Result<u64, String> {
        let entry = self.handles.get_mut(&number).ok_or("Bad file number")?;

        match &mut entry.handle {
            FileHandle::Input(reader) => {
                Ok(reader.get_ref().metadata().map_err(io_error)?.len())
            }

            FileHandle::Output { writer, .. } => {
                writer.flush().map_err(io_error)?;

                Ok(writer.get_ref().metadata().map_err(io_error)?.len())
            }
        }
    }

    pub fn loc(&mut self, number: u8) -> Result<u64, String> {
        let entry = self.handles.get_mut(&number).ok_or("Bad file number")?;

        let position = match &mut entry.handle {
            FileHandle::Input(reader) => { reader.stream_position().map_err(io_error)? }

            FileHandle::Output { writer, .. } => {
                writer.flush().map_err(io_error)?;

                writer.get_ref().metadata().map_err(io_error)?.len()
            }
        };

        Ok(position / 128)
    }

    pub fn kill(&self, path: &str) -> Result<(), String> {
        if path.is_empty() || path.contains('*') || path.contains('?') {
            return Err("Bad file name".into());
        }

        let path = Path::new(path);

        self.ensure_closed(path)?;

        fs::remove_file(path).map_err(io_error)
    }

    pub fn rename(&self, source: &str, destination: &str) -> Result<(), String> {
        let source = Path::new(source);
        let destination = Path::new(destination);

        self.ensure_closed(source)?;

        match fs::symlink_metadata(destination) {
            Ok(_) => {
                return Err("File already exists".into());
            }

            Err(e) if e.kind() == io::ErrorKind::NotFound => {}

            Err(e) => {
                return Err(io_error(e));
            }
        }

        fs::rename(source, destination).map_err(io_error)
    }

    pub fn list_files(&self, spec: &str) -> Result<Vec<String>, String> {
        let path = Path::new(spec);

        let (directory, pattern) = if path.is_dir() {
            (path, "*")
        } else {
            let directory = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let pattern = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("*");

            (directory, pattern)
        };

        let mut names = Vec::new();

        for entry in fs::read_dir(directory).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let name = entry.file_name().to_string_lossy().into_owned();

            if wildcard_match(pattern, &name) {
                let kind = entry.file_type().map_err(io_error)?;

                if kind.is_dir() {
                    names.push(format!("{name}/"));
                } else {
                    names.push(name);
                }
            }
        }

        names.sort();

        Ok(names)
    }
}

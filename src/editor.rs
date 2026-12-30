use std::collections::BTreeMap;
use std::io::{ self, BufRead, Write };
use crate::{ compiler::compile, vm::{ Vm, VmStatus } };

#[derive(Default)]
pub struct Editor {
    pub lines: BTreeMap<u32, String>,
}

fn parse_range(args: &str) -> Result<(u32, u32), String> {
    let args = args.trim();

    if args.is_empty() || args == "-" {
        return Err("expected line number".into());
    }

    let parse = |s: &str| {
        s.trim()
            .parse::<u32>()
            .map_err(|_| "invalid line number".to_string())
    };

    let (start, end) = if let Some((a, b)) = args.split_once('-') {
        let start = if a.trim().is_empty() { 0 } else { parse(a)? };

        let end = if b.trim().is_empty() { u32::MAX } else { parse(b)? };

        (start, end)
    } else {
        let line = parse(args)?;
        (line, line)
    };

    if start > end {
        return Err("invalid line range".into());
    }

    Ok((start, end))
}

fn parse_renum_args(args: &str) -> Result<(u32, u32, u32), String> {
    let parts: Vec<&str> = args.split(',').collect();

    if parts.len() > 3 {
        return Err("invalid RENUM arguments".into());
    }

    let parse = |index: usize, default: u32| -> Result<u32, String> {
        match parts.get(index).map(|s| s.trim()) {
            None | Some("") => Ok(default),

            Some(value) => value.parse::<u32>().map_err(|_| "invalid RENUM number".into()),
        }
    };

    let new_start = parse(0, 10)?;
    let old_start = parse(1, 0)?;
    let step = parse(2, 10)?;

    Ok((new_start, old_start, step))
}

fn rewrite_targets(source: &str, mapping: &BTreeMap<u32, u32>) -> Result<String, String> {
    let bytes = source.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            // 작은따옴표 주석 무시
            b'\'' => {
                break;
            }

            // 문자열 내부 무시
            b'"' => {
                i += 1;

                while i < bytes.len() && bytes[i] != b'"' {
                    i += 1;
                }

                if i < bytes.len() {
                    i += 1;
                }
            }

            // 키워드 및 식별자
            b'A'..=b'Z' | b'a'..=b'z' | b'_' => {
                let begin = i;

                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }

                if bytes.get(i) == Some(&b'$') {
                    i += 1;
                }

                let word = source[begin..i].to_ascii_uppercase();

                if word == "REM" {
                    break;
                }

                if matches!(
                    word.as_str(),
                    "GOTO" | "THEN" | "GOSUB" | "RESUME"
                ) {
                    use crate::scanner::{scan, Token};

                    let prefix = scan(&source[..begin])?;

                    let is_on =
                        prefix.first() == Some(&Token::On);

                    let special_on = is_on && matches!(
                        prefix.get(1),
                        Some(Token::Error | Token::Key)
                    );

                    let multiple = is_on
                        && !special_on
                        && matches!(word.as_str(), "GOTO" | "GOSUB");

                    let mut replacements = Vec::new();

                    loop {
                        while i < bytes.len()
                            && bytes[i].is_ascii_whitespace()
                        {
                            i += 1;
                        }

                        let start = i;

                        while i < bytes.len()
                            && (bytes[i].is_ascii_digit()
                                || bytes[i] == b'.')
                        {
                            i += 1;
                        }

                        if start == i {
                            break;
                        }

                        let number = source[start..i]
                            .parse::<f64>()
                            .map_err(|_| "invalid jump target")?;

                        if number < 0.0
                            || number > u32::MAX as f64
                            || number.fract() != 0.0
                        {
                            return Err("invalid jump target".into());
                        }

                        let old = number as u32;

                        // RESUME 0, ON ERROR GOTO 0,
                        // ON KEY(n) GOSUB 0은 변경하지 않음
                        if old != 0
                            || !(word == "RESUME" || special_on)
                        {
                            let new = mapping.get(&old)
                                .ok_or_else(|| {
                                    format!("undefined line {old}")
                                })?;

                            replacements.push(
                                (start..i, new.to_string())
                            );
                        }

                        if !multiple {
                            break;
                        }

                        while i < bytes.len()
                            && bytes[i].is_ascii_whitespace()
                        {
                            i += 1;
                        }

                        if bytes.get(i) != Some(&b',') {
                            break;
                        }

                        i += 1;
                    }

                    let mut result = source.to_string();

                    // 뒤에서부터 변경해야 문자열 위치가 유지됨
                    for (range, value) in replacements.into_iter().rev() {
                        result.replace_range(range, &value);
                    }

                    return Ok(result);
                }
            }

            _ => {
                i += 1;
            }
        }
    }

    Ok(source.to_string())
}

pub fn repl(dump: bool) -> Result<(), String> {
    let mut editor = Editor::default();

    let mut suspended: Option<Vm> = None;
    let mut trace_enabled = false;

    let stdin = io::stdin();
    let stdout = io::stdout();

    let mut input = stdin.lock();
    let mut out = stdout.lock();

    loop {
        writeln!(out, "Ok").map_err(|e| e.to_string())?;

        out.flush().map_err(|e| e.to_string())?;

        let mut buffer = String::new();

        if input.read_line(&mut buffer).map_err(|e| e.to_string())? == 0 {
            break;
        }

        let line = buffer.trim();

        if line.is_empty() {
            continue;
        }

        let (head, args) = line.split_once(char::is_whitespace).unwrap_or((line, ""));

        let args = args.trim();

        // 행 번호가 있으면 프로그램에 저장
        if let Ok(number) = head.parse::<u32>() {
            editor.insert(number, args);
            suspended = None;
            continue;
        }

        let command = head.to_ascii_uppercase();

        if command == "QUIT" || command == "SYSTEM" {
            break;
        }

        let result = (|| -> Result<(), String> {
            match command.as_str() {
                "CLS" => {
                    write!(out, "\x1b[2J\x1b[H").map_err(|e| e.to_string())?;

                    out.flush().map_err(|e| e.to_string())?;
                }
                "DELETE" => {
                    let (start, end) = parse_range(args)?;
                    editor.delete(start, end);
                    suspended = None;
                }

                "LIST" => {
                    let (start, end) = if args.is_empty() {
                        (0, u32::MAX)
                    } else {
                        parse_range(args)?
                    };

                    for (line, code) in editor.lines.range(start..=end) {
                        writeln!(out, "{line} {code}").map_err(|e| e.to_string())?;
                    }
                }

                "RUN" => {
                    suspended = None;

                    let source = editor.source();
                    let chunk = compile(&source)?;

                    if dump {
                        eprint!("{}", chunk.disassemble()?);
                    }

                    let mut vm = Vm::new(&chunk);

                    vm.set_trace(trace_enabled);

                    let result = vm.run_until_stop(&mut input, &mut out);

                    trace_enabled = vm.trace_enabled();

                    let status = result?;

                    if status == VmStatus::Stopped {
                        suspended = Some(vm);
                    }
                }

                "CONT" => {
                    let mut vm = suspended.take().ok_or("Can't continue")?;

                    let result = vm.run_until_stop(&mut input, &mut out);

                    trace_enabled = vm.trace_enabled();

                    let status = result?;

                    if status == VmStatus::Stopped {
                        suspended = Some(vm);
                    }
                }

                "NEW" => {
                    editor.lines.clear();
                    suspended = None;
                    trace_enabled = false;
                }

                "RENUM" => {
                    let (new_start, old_start, step) = parse_renum_args(args)?;

                    editor.renum(new_start, old_start, step)?;
                    suspended = None;
                }

                "TRON" => {
                    trace_enabled = true;

                    if let Some(vm) = suspended.as_mut() {
                        vm.set_trace(true);
                    }
                }

                "TROFF" => {
                    trace_enabled = false;

                    if let Some(vm) = suspended.as_mut() {
                        vm.set_trace(false);
                    }
                }

                _ => {
                    return Err("unknown command".into());
                }
            }

            Ok(())
        })();

        if let Err(error) = result {
            writeln!(out, "Error: {error}").map_err(|e| e.to_string())?;
        }
    }

    Ok(())
}

impl Editor {
    pub fn insert(&mut self, line: u32, source: &str) {
        if source.trim().is_empty() {
            self.lines.remove(&line);
        } else {
            self.lines.insert(line, source.to_string());
        }
    }

    pub fn delete(&mut self, start: u32, end: u32) {
        self.lines.retain(|&line, _| { line < start || line > end });
    }

    pub fn renum(&mut self, new_start: u32, old_start: u32, step: u32) -> Result<(), String> {
        if step == 0 {
            return Err("RENUM step must not be zero".into());
        }

        let mut mapping = BTreeMap::new();
        let mut next = new_start as u64;
        let mut previous = None;

        // 기존 행 번호 -> 새로운 행 번호
        for &old in self.lines.keys() {
            let new = if old < old_start {
                old
            } else {
                if next > 65529 {
                    return Err("line number out of range".into());
                }

                let number = next as u32;
                next += step as u64;

                number
            };

            // 기존 프로그램 순서를 바꾸면 안 됨
            if previous.is_some_and(|prev| new <= prev) {
                return Err("RENUM changes line order".into());
            }

            mapping.insert(old, new);
            previous = Some(new);
        }

        let mut updated = BTreeMap::new();

        for (&old, source) in &self.lines {
            let new = mapping[&old];

            // GOTO, THEN 참조 번호도 수정
            let code = rewrite_targets(source, &mapping).map_err(|e| format!("line {old}: {e}"))?;

            updated.insert(new, code);
        }

        self.lines = updated;

        Ok(())
    }

    pub fn source(&self) -> String {
        self.lines
            .iter()
            .map(|(line, source)| { format!("{line} {source}\n") })
            .collect()
    }
}

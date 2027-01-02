//! 朗读文本预处理：清理 Markdown 并按标点切句。

/// 单句最多字符数（与前端分句窗口一致）。
pub const MAX_CHARS: usize = 60;

/// 去掉 Markdown 语法，只保留可朗读的正文。
pub fn clean_markdown(input: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for raw in input.lines() {
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let l = clean_line(line);
        let l = l.trim();
        if l.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(l);
    }
    out
}

fn clean_line(line: &str) -> String {
    let mut s = line;
    // 行首标记：引用、标题、列表
    loop {
        let t = s.trim_start();
        if let Some(rest) = t.strip_prefix('>') {
            s = rest;
        } else if t.starts_with('#') {
            s = t.trim_start_matches('#');
        } else if let Some(rest) = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
            .or_else(|| t.strip_prefix("• "))
        {
            s = rest;
        } else {
            // 有序列表：1. / 12)
            let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
            let after = t[digits..].trim_start();
            if digits > 0
                && (after.starts_with(". ") || after.starts_with(") "))
            {
                s = &after[2..];
            } else {
                break;
            }
        }
    }
    // 分隔线
    if !s.trim().is_empty()
        && s.trim()
            .chars()
            .all(|c| matches!(c, '-' | '*' | '_' | ' '))
    {
        return String::new();
    }

    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // 图片 ![alt](url) 整段丢弃
        if c == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some((_, end)) = skip_link(&chars, i + 1) {
                i = end;
                continue;
            }
        }
        // 链接 [text](url) → text
        if c == '[' {
            if let Some((close, end)) = skip_link(&chars, i) {
                for &ch in &chars[i + 1..close] {
                    out.push(ch);
                }
                i = end;
                continue;
            }
        }
        // 行内代码
        if c == '`' {
            i += 1;
            continue;
        }
        // 强调标记
        if matches!(c, '*' | '_' | '~') {
            i += 1;
            continue;
        }
        // 表格竖线
        if c == '|' {
            out.push(' ');
            i += 1;
            continue;
        }
        // HTML 标签
        if c == '<' {
            if let Some(pos) = chars[i..].iter().position(|&x| x == '>') {
                let seg: String = chars[i + 1..i + pos].iter().collect();
                if !seg.contains(char::is_whitespace) && !seg.is_empty() {
                    i += pos + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out.trim().to_string()
}

/// 从 `[` 位置起找到匹配的 `](...)`，返回（`]` 下标，`)` 之后的下标）。
fn skip_link(chars: &[char], start: usize) -> Option<(usize, usize)> {
    let mut i = start + 1;
    while i < chars.len() && chars[i] != ']' {
        i += 1;
    }
    if i + 1 >= chars.len() || chars[i + 1] != '(' {
        return None;
    }
    let mut j = i + 2;
    while j < chars.len() && chars[j] != ')' {
        j += 1;
    }
    if j >= chars.len() {
        return None;
    }
    Some((i, j + 1))
}

/// 清理 Markdown 后按标点切句，每句不超过 [`MAX_CHARS`] 字。
pub fn sentences(input: &str) -> Vec<String> {
    let cleaned = clean_markdown(input);
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in cleaned.chars() {
        cur.push(c);
        if matches!(c, '。' | '！' | '？' | '!' | '?' | '；' | ';' | '…' | '\n') {
            flush(&mut cur, &mut out);
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn flush(cur: &mut String, out: &mut Vec<String>) {
    let text = cur.trim();
    let text = text.to_string();
    cur.clear();
    if !text.is_empty() && text.chars().any(|c| c.is_alphanumeric()) {
        push_limited(text, out);
    }
}

/// 超长句按逗号等次级标点拆分，仍超长则硬切。
fn push_limited(text: String, out: &mut Vec<String>) {
    if text.chars().count() <= MAX_CHARS {
        out.push(text);
        return;
    }
    let mut chunk = String::new();
    for c in text.chars() {
        chunk.push(c);
        let secondary = matches!(c, '，' | ',' | '、' | '：' | ':');
        if secondary || chunk.chars().count() >= MAX_CHARS {
            let t = chunk.trim().to_string();
            chunk.clear();
            if t.chars().any(|x| x.is_alphanumeric()) {
                out.push(t);
            }
        }
    }
    let t = chunk.trim().to_string();
    if t.chars().any(|x| x.is_alphanumeric()) {
        out.push(t);
    }
}

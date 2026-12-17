use std::collections::{HashMap, HashSet};

use super::SystemFiles;
use super::help::{
    HelpUiMode, PLATFORM_BOOKS, decode_basic_entities, extract_html_title, has_interface_suffix,
    is_empty_html, parse_book_name, parse_categories_named, parse_index, parse_toc,
    with_interface_suffix,
};
use super::wire::esc;

const MAX_RESULTS: usize = 10;

const SCORE_EPS: f32 = 1.192_092_9e-7;

pub(super) const END_MARKER: &str = "136e4379-7a46-422d-9bb4-7304477f9d84";

struct HelpDoc {
    book_lower: String,
    page: String,
    url: String,
    title: String,
    title_lower: String,
    word_count: u32,
    categories: Vec<String>,
}

pub(super) struct HelpSearchIndex {
    docs: Vec<HelpDoc>,
    postings: HashMap<String, Vec<(usize, Vec<u32>)>>,
    book_pages: HashMap<String, HashSet<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HelpHit {
    pub(super) url: String,
    pub(super) title: String,
}

impl HelpSearchIndex {
    pub(super) fn load(files: &SystemFiles) -> Self {
        let mut docs: Vec<HelpDoc> = Vec::new();
        let mut postings_map: HashMap<String, HashMap<usize, Vec<u32>>> = HashMap::new();
        let mut book_pages: HashMap<String, HashSet<String>> = HashMap::new();

        for &book in &PLATFORM_BOOKS {
            let book_meta_pkg = format!("help-meta:{book}");
            let book_help_pkg = format!("help:{book}");
            let bname = files(&book_meta_pkg, "book.txt")
                .and_then(|b| parse_book_name(&b))
                .unwrap_or_else(|| book.to_owned());
            let bname_lower = bname.to_ascii_lowercase();

            let mut candidates: Vec<String> = Vec::new();
            let mut cats_by_lower: HashMap<String, Vec<String>> = HashMap::new();

            if let Some(toc_bytes) = files(&book_meta_pkg, "toc.json")
                && let Some(entries) = parse_toc(&toc_bytes)
            {
                for entry in entries {
                    let p = entry.path.trim_start_matches('/');
                    if !p.is_empty() {
                        candidates.push(p.to_owned());
                    }
                }
            }
            if let Some(idx_bytes) = files(&book_meta_pkg, "index.json")
                && let Some(items) = parse_index(&idx_bytes)
            {
                for item in items {
                    for raw_p in item.pages {
                        let p = raw_p.trim_start_matches('/');
                        if !p.is_empty() {
                            candidates.push(p.to_owned());
                        }
                    }
                }
            }
            if let Some(cat_bytes) = files(&book_help_pkg, "__categories__") {
                for (page, cats) in parse_categories_named(&cat_bytes) {
                    let upper_cats: Vec<String> =
                        cats.into_iter().map(|c| c.to_ascii_uppercase()).collect();
                    cats_by_lower.insert(page.to_lowercase(), upper_cats);
                    candidates.push(page);
                }
            }

            if candidates.is_empty() {
                continue;
            }

            let pages_set = book_pages.entry(bname_lower.clone()).or_default();
            let mut seen_pages: HashSet<String> = HashSet::new();
            for page in candidates {
                let page_lower = page.to_lowercase();
                if !seen_pages.insert(page_lower.clone()) {
                    continue;
                }
                if is_non_html_asset(&page_lower) {
                    continue;
                }
                let Some(raw) = files(&book_help_pkg, &page) else {
                    continue;
                };
                pages_set.insert(page_lower.clone());
                if is_empty_html(&raw) {
                    continue;
                }
                let Some(title) = extract_html_title(&raw) else {
                    continue;
                };
                let title = title.trim().to_owned();
                if title.is_empty() {
                    continue;
                }
                let words = extract_body_words(&raw);
                let Ok(word_count) = u32::try_from(words.len()) else {
                    continue;
                };
                if word_count == 0 {
                    continue;
                }
                let doc_id = docs.len();
                let categories = cats_by_lower.get(&page_lower).cloned().unwrap_or_default();
                let url = format!("v8help://{bname}/{page}");
                let title_lower = title.to_lowercase();
                docs.push(HelpDoc {
                    book_lower: bname_lower.clone(),
                    page,
                    url,
                    title,
                    title_lower,
                    word_count,
                    categories,
                });

                for (pos, word) in words.into_iter().enumerate() {
                    let pos_u32 = u32::try_from(pos).unwrap_or(u32::MAX);
                    let stem = stem_word(&word);
                    add_pos(&mut postings_map, &word, doc_id, pos_u32);
                    if stem != word {
                        add_pos(&mut postings_map, &stem, doc_id, pos_u32);
                    }
                }
            }
        }

        let postings = postings_map
            .into_iter()
            .map(|(k, m)| {
                let mut list: Vec<(usize, Vec<u32>)> = m.into_iter().collect();
                list.sort_by_key(|(doc_id, _)| *doc_id);
                (k, list)
            })
            .collect();

        Self {
            docs,
            postings,
            book_pages,
        }
    }

    pub(super) fn search(&self, pattern: &str, category: &str, ui: HelpUiMode) -> Vec<HelpHit> {
        if self.docs.is_empty() {
            return Vec::new();
        }
        let sanitized = sanitize_query(pattern);
        let tokens = lex_query(&sanitized);
        if tokens.is_empty() {
            return Vec::new();
        }
        let has_ops = tokens.iter().any(|t| !matches!(t, Token::Word(_)));
        let rpn_tokens = if has_ops {
            tokens
        } else {
            if tokens
                .iter()
                .any(|t| matches!(t, Token::Word(w) if w == "*"))
            {
                return Vec::new();
            }
            let mut joined = Vec::with_capacity(tokens.len().saturating_mul(2));
            for (i, tok) in tokens.into_iter().enumerate() {
                if i > 0 {
                    joined.push(Token::And);
                }
                joined.push(tok);
            }
            joined
        };

        let Ok(rpn) = to_rpn(rpn_tokens) else {
            return Vec::new();
        };
        let cat_upper = category.to_ascii_uppercase();
        let Ok(eval) = self.eval_rpn(&rpn, &cat_upper) else {
            return Vec::new();
        };
        if eval.docs.is_empty() {
            return Vec::new();
        }

        let n_docs = self.docs.len() as f32;
        let mut word_dfs: HashMap<usize, u32> = HashMap::new();
        for term_map in eval.docs.values() {
            for &term_idx in term_map.keys() {
                *word_dfs.entry(term_idx).or_insert(0) += 1;
            }
        }
        let m_terms = word_dfs.len();
        let mut q_norm_sq: f32 = 0.0;
        for &df in word_dfs.values() {
            if df > 0 {
                let idf = (n_docs / (df as f32)).ln() + 1.0;
                q_norm_sq += idf * idf;
            }
        }
        let q_norm = q_norm_sq.sqrt();

        let mut scored: Vec<(usize, f32)> = Vec::with_capacity(eval.docs.len());
        for (doc_id, term_map) in &eval.docs {
            let Some(doc) = self.docs.get(*doc_id) else {
                continue;
            };
            if !self.passes_interface_suffix(doc, ui) {
                continue;
            }
            let mut score: f32 = 0.0;
            let mut prox_sum: f32 = 0.0;
            for (&term_idx, positions) in term_map {
                let tf_ratio = (positions.len() as f32) / (doc.word_count as f32);
                let tf = (f64::from(tf_ratio) + 1.0).ln() as f32;
                let (idf, prox) = if m_terms > 1 {
                    let df = word_dfs.get(&term_idx).copied().unwrap_or(1).max(1);
                    let idf = (n_docs / (df as f32)).ln() + 1.0;
                    let prox = calc_proximity(term_idx, positions, term_map);
                    (idf, prox)
                } else {
                    (1.0, 0.0)
                };
                score += idf * tf;
                prox_sum += prox;
            }
            if m_terms > 1 && q_norm > 0.0 {
                score /= q_norm;
            }
            score += prox_sum * 10.0;
            scored.push((*doc_id, score));
        }

        scored.sort_by(|&(a_id, a_sc), &(b_id, b_sc)| {
            if (a_sc - b_sc).abs() < SCORE_EPS {
                let a_t = self.docs.get(a_id).map_or("", |d| d.title_lower.as_str());
                let b_t = self.docs.get(b_id).map_or("", |d| d.title_lower.as_str());
                a_t.cmp(b_t)
            } else {
                b_sc.total_cmp(&a_sc)
            }
        });

        let mut seen_urls: HashSet<String> = HashSet::new();
        let mut out = Vec::with_capacity(MAX_RESULTS);
        for (doc_id, _) in scored {
            let Some(doc) = self.docs.get(doc_id) else {
                continue;
            };
            let base_url = doc.url.split('#').next().unwrap_or(&doc.url);
            if seen_urls.insert(base_url.to_lowercase()) {
                out.push(HelpHit {
                    url: base_url.to_owned(),
                    title: doc.title.clone(),
                });
                if out.len() >= MAX_RESULTS {
                    break;
                }
            }
        }
        out
    }

    fn passes_interface_suffix(&self, doc: &HelpDoc, ui: HelpUiMode) -> bool {
        if has_interface_suffix(&doc.page) {
            matches!(ui, HelpUiMode::Modern { .. })
        } else {
            match ui {
                HelpUiMode::Legacy82 => true,
                HelpUiMode::Modern { suffix } => {
                    let suffixed = with_interface_suffix(&doc.page, suffix).to_lowercase();
                    !self
                        .book_pages
                        .get(&doc.book_lower)
                        .is_some_and(|set| set.contains(&suffixed))
                }
            }
        }
    }

    fn doc_matches_category(&self, doc_id: usize, cat_upper: &str) -> bool {
        let Some(doc) = self.docs.get(doc_id) else {
            return false;
        };
        doc.categories.is_empty() || doc.categories.iter().any(|c| c == cat_upper)
    }

    fn lookup_term(&self, word: &str, term_idx: usize, cat_upper: &str) -> EvalSet {
        let mut docs: HashMap<usize, HashMap<usize, Vec<u32>>> = HashMap::new();
        if word.contains('*') {
            for (key, list) in &self.postings {
                if glob_match(word, key) {
                    for (doc_id, positions) in list {
                        if !self.doc_matches_category(*doc_id, cat_upper) {
                            continue;
                        }
                        let entry = docs
                            .entry(*doc_id)
                            .or_default()
                            .entry(term_idx)
                            .or_default();
                        merge_positions(entry, positions);
                    }
                }
            }
        } else {
            let stem = stem_word(word);
            let keys: [&str; 2] = [word, &stem];
            for (ki, key) in keys.iter().enumerate() {
                if ki == 1 && *key == word {
                    continue;
                }
                if let Some(list) = self.postings.get(*key) {
                    for (doc_id, positions) in list {
                        if !self.doc_matches_category(*doc_id, cat_upper) {
                            continue;
                        }
                        let entry = docs
                            .entry(*doc_id)
                            .or_default()
                            .entry(term_idx)
                            .or_default();
                        merge_positions(entry, positions);
                    }
                }
            }
        }
        EvalSet { docs }
    }

    fn eval_rpn(&self, rpn: &[Token], cat_upper: &str) -> Result<EvalSet, ()> {
        let mut stack: Vec<EvalSet> = Vec::new();
        let mut next_term_idx: usize = 0;
        for tok in rpn {
            match tok {
                Token::Word(w) => {
                    let set = self.lookup_term(w, next_term_idx, cat_upper);
                    next_term_idx += 1;
                    stack.push(set);
                }
                Token::Or => {
                    let b = stack.pop().ok_or(())?;
                    let mut a = stack.pop().ok_or(())?;
                    for (doc_id, terms) in b.docs {
                        let entry = a.docs.entry(doc_id).or_default();
                        for (ti, pos) in terms {
                            merge_positions(entry.entry(ti).or_default(), &pos);
                        }
                    }
                    stack.push(a);
                }
                Token::And => {
                    let b = stack.pop().ok_or(())?;
                    let a = stack.pop().ok_or(())?;
                    let mut out = HashMap::new();
                    for (doc_id, mut terms_a) in a.docs {
                        if let Some(terms_b) = b.docs.get(&doc_id) {
                            for (&ti, pos) in terms_b {
                                merge_positions(terms_a.entry(ti).or_default(), pos);
                            }
                            out.insert(doc_id, terms_a);
                        }
                    }
                    stack.push(EvalSet { docs: out });
                }
                Token::Not => {
                    let b = stack.pop().ok_or(())?;
                    let mut a = stack.pop().ok_or(())?;
                    a.docs.retain(|doc_id, _| !b.docs.contains_key(doc_id));
                    stack.push(a);
                }
                Token::Near(min_d, max_d) => {
                    let b = stack.pop().ok_or(())?;
                    let a = stack.pop().ok_or(())?;
                    let mut out = HashMap::new();
                    for (doc_id, mut terms_a) in a.docs {
                        if let Some(terms_b) = b.docs.get(&doc_id)
                            && near_match(&terms_a, terms_b, *min_d, *max_d)
                        {
                            for (&ti, pos) in terms_b {
                                merge_positions(terms_a.entry(ti).or_default(), pos);
                            }
                            out.insert(doc_id, terms_a);
                        }
                    }
                    stack.push(EvalSet { docs: out });
                }
            }
        }
        if stack.len() != 1 {
            return Err(());
        }
        stack.pop().ok_or(())
    }
}

struct EvalSet {
    docs: HashMap<usize, HashMap<usize, Vec<u32>>>,
}

fn add_pos(
    map: &mut HashMap<String, HashMap<usize, Vec<u32>>>,
    term: &str,
    doc_id: usize,
    pos: u32,
) {
    let list = map
        .entry(term.to_owned())
        .or_default()
        .entry(doc_id)
        .or_default();
    if list.last().copied() != Some(pos) {
        list.push(pos);
    }
}

fn merge_positions(dst: &mut Vec<u32>, src: &[u32]) {
    dst.extend_from_slice(src);
    dst.sort_unstable();
    dst.dedup();
}

fn near_match(
    a: &HashMap<usize, Vec<u32>>,
    b: &HashMap<usize, Vec<u32>>,
    min_d: i64,
    max_d: i64,
) -> bool {
    for pa_list in a.values() {
        for pb_list in b.values() {
            for &pa in pa_list {
                for &pb in pb_list {
                    let diff = i64::from(pb) - i64::from(pa);
                    if diff >= min_d && diff <= max_d {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn calc_proximity(term_idx: usize, positions: &[u32], all: &HashMap<usize, Vec<u32>>) -> f32 {
    let mut min_dist: u32 = u32::MAX;
    let mut ties: i32 = 0;
    for (&other_idx, other_pos) in all {
        if other_idx == term_idx {
            continue;
        }
        for &p1 in positions {
            for &p2 in other_pos {
                let d = p1.abs_diff(p2);
                if d == 0 {
                    continue;
                }
                if d < min_dist {
                    min_dist = d;
                    ties = 0;
                } else if d == min_dist {
                    ties = ties.saturating_add(1);
                }
            }
        }
    }
    if min_dist == u32::MAX || min_dist >= 11 {
        return 0.0;
    }
    let base: f32 = match min_dist {
        1 => 5.0,
        2 => 1.4,
        3 => 1.0,
        4 => 0.94,
        5 => 0.82,
        6 => 0.76,
        7 => 0.70,
        8 => 0.64,
        9 | 10 => 0.60,
        _ => 0.0,
    };
    let t1 = ties.min(9) as f32 * 0.05;
    let t2 = (ties - 9).min(99) as f32 * 0.005;
    (base + t1 + t2).max(0.0)
}

pub(super) fn sanitize_query(pattern: &str) -> String {
    pattern
        .chars()
        .map(|c| match c {
            '&' | '|' | ',' | '~' | '[' | ']' | '(' | ')' | '#' | '!' | '"' => ' ',
            other => other,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Or,
    And,
    Not,
    Near(i64, i64),
}

impl Token {
    fn precedence(&self) -> u8 {
        match self {
            Token::Or => 10,
            Token::And | Token::Not => 20,
            Token::Near(_, _) => 30,
            Token::Word(_) => 0,
        }
    }
}

fn lex_query(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut out = Vec::new();
    while let Some(&c) = chars.get(i) {
        if c == ' ' || c == '\u{a0}' {
            i += 1;
            continue;
        }
        if let Some((tok, next_i)) = try_match_keyword_op(&chars, i) {
            out.push(tok);
            i = next_i;
            continue;
        }
        if c.is_alphanumeric() || c == '*' {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|ch| ch.is_alphanumeric() || *ch == '*')
            {
                i += 1;
            }
            if let Some(slice) = chars.get(start..i) {
                let word: String = slice.iter().collect();
                let folded = fold_word(&word);
                if !folded.is_empty() {
                    out.push(Token::Word(folded));
                }
            }
            continue;
        }
        i += 1;
    }
    let _ = n;
    out
}

fn is_boundary(chars: &[char], idx: usize) -> bool {
    chars.get(idx).is_none_or(|c| !c.is_alphanumeric())
}

fn starts_with_chars(chars: &[char], at: usize, kw: &[char]) -> bool {
    chars.get(at..at + kw.len()) == Some(kw)
}

fn try_match_keyword_op(chars: &[char], i: usize) -> Option<(Token, usize)> {
    type KwOp = (&'static [char], fn() -> Token);
    const OPS: [KwOp; 6] = [
        (&['A', 'N', 'D'], || Token::And),
        (&['O', 'R'], || Token::Or),
        (&['N', 'O', 'T'], || Token::Not),
        (&['И', 'Л', 'И'], || Token::Or),
        (&['Н', 'Е'], || Token::Not),
        (&['И'], || Token::And),
    ];
    for (kw, mk) in OPS {
        if starts_with_chars(chars, i, kw) && is_boundary(chars, i + kw.len()) {
            return Some((mk(), i + kw.len()));
        }
    }
    for kw in [&['N', 'E', 'A', 'R'][..], &['Р', 'Я', 'Д', 'О', 'М'][..]] {
        if starts_with_chars(chars, i, kw) {
            let after = i + kw.len();
            if chars.get(after) == Some(&'/') {
                let mut j = after + 1;
                let sign = match chars.get(j) {
                    Some(&'+') => {
                        j += 1;
                        1i8
                    }
                    Some(&'-') => {
                        j += 1;
                        -1i8
                    }
                    _ => 0i8,
                };
                let dstart = j;
                while chars.get(j).is_some_and(|c| c.is_ascii_digit()) {
                    j += 1;
                }
                if j > dstart
                    && is_boundary(chars, j)
                    && let Some(digits) = chars.get(dstart..j)
                    && let Ok(dist) = digits.iter().collect::<String>().parse::<i64>()
                {
                    let (lo, hi) = match sign {
                        1 => (0, dist),
                        -1 => (-dist, 0),
                        _ => (-dist, dist),
                    };
                    return Some((Token::Near(lo, hi), j));
                }
            } else if is_boundary(chars, after) {
                return Some((Token::Near(-8, 8), after));
            }
        }
    }
    None
}

fn to_rpn(tokens: Vec<Token>) -> Result<Vec<Token>, ()> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut ops: Vec<Token> = Vec::new();
    for tok in tokens {
        match tok {
            Token::Word(_) => out.push(tok),
            op => {
                while let Some(top) = ops.last() {
                    if top.precedence() >= op.precedence() {
                        if let Some(popped) = ops.pop() {
                            out.push(popped);
                        }
                    } else {
                        break;
                    }
                }
                ops.push(op);
            }
        }
    }
    while let Some(op) = ops.pop() {
        out.push(op);
    }
    Ok(out)
}

fn fold_word(w: &str) -> String {
    w.to_lowercase().replace('ё', "е")
}

fn is_non_html_asset(page_lower: &str) -> bool {
    page_lower == "__categories__"
        || page_lower.ends_with(".png")
        || page_lower.ends_with(".gif")
        || page_lower.ends_with(".jpg")
        || page_lower.ends_with(".jpeg")
        || page_lower.ends_with(".bmp")
        || page_lower.ends_with(".svg")
        || page_lower.ends_with(".css")
        || page_lower.ends_with(".js")
        || page_lower.ends_with(".st")
}

fn extract_body_words(raw: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw));
    let upper = text.to_ascii_uppercase();
    let body_slice = if let Some(b_start) = upper.find("<BODY") {
        text.get(b_start..).unwrap_or(&text)
    } else {
        &text
    };
    let mut plain = String::with_capacity(body_slice.len());
    let mut in_tag = false;
    let mut tag_buf = String::new();
    let mut skip_depth: usize = 0;
    for c in body_slice.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag_buf.clear();
                plain.push(' ');
            }
            '>' if in_tag => {
                in_tag = false;
                let t_up = tag_buf.trim().to_ascii_uppercase();
                if t_up.starts_with("SCRIPT") || t_up.starts_with("STYLE") {
                    skip_depth = skip_depth.saturating_add(1);
                } else if t_up.starts_with("/SCRIPT") || t_up.starts_with("/STYLE") {
                    skip_depth = skip_depth.saturating_sub(1);
                }
            }
            _ if in_tag => tag_buf.push(c),
            _ if skip_depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let decoded = decode_basic_entities(&plain);
    let mut words = Vec::new();
    let mut cur = String::new();
    for c in decoded.chars() {
        if c.is_alphanumeric() {
            for lc in c.to_lowercase() {
                cur.push(if lc == 'ё' { 'е' } else { lc });
            }
        } else if !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn stem_word(w: &str) -> String {
    let chars: Vec<char> = w.chars().collect();
    if chars.len() <= 3 || !chars.iter().any(|&c| ('а'..='я').contains(&c)) {
        return w.to_owned();
    }
    let rv = chars
        .iter()
        .position(|&c| matches!(c, 'а' | 'е' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я'))
        .map(|i| i + 1);
    let Some(rv) = rv else {
        return w.to_owned();
    };
    if rv >= chars.len() {
        return w.to_owned();
    }
    let head: String = chars.get(..rv).unwrap_or(&[]).iter().collect();
    let tail: String = chars.get(rv..).unwrap_or(&[]).iter().collect();
    const ENDINGS: [&str; 48] = [
        "иями", "ями", "ами", "ией", "иям", "ием", "иях", "ого", "ему", "ыми", "ими", "его", "ому",
        "ее", "ие", "ые", "ое", "ей", "ий", "ый", "ой", "ем", "им", "ым", "ом", "их", "ых", "ую",
        "юю", "ая", "яя", "ою", "ею", "ам", "ям", "ах", "ях", "ов", "ев", "ия", "ья", "ье", "ии",
        "еи", "ию", "ью", "а", "е",
    ];
    const SHORT_ENDINGS: [&str; 8] = ["и", "о", "у", "ы", "ь", "ю", "я", "й"];
    for end in ENDINGS.iter().chain(SHORT_ENDINGS.iter()) {
        if let Some(stripped) = tail.strip_suffix(end) {
            let new_len = head.chars().count() + stripped.chars().count();
            if new_len >= 3 {
                return format!("{head}{stripped}");
            }
        }
    }
    w.to_owned()
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;
    while ti < t.len() {
        if p.get(pi) == Some(&'*') {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if p.get(pi) == t.get(ti) {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while p.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi == p.len()
}

fn highlight_title(title: &str, raw_pattern: &str) -> Option<String> {
    if raw_pattern.is_empty() {
        return None;
    }
    let pat_chars: Vec<char> = raw_pattern.to_lowercase().chars().collect();
    if pat_chars.is_empty() {
        return None;
    }
    let title_chars: Vec<char> = title.chars().collect();
    let lower_chars: Vec<char> = title_chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let plen = pat_chars.len();
    if lower_chars.len() < plen {
        return None;
    }
    let mut out = String::with_capacity(title.len() + 32);
    let mut i = 0usize;
    let mut matched = false;
    let push_fmt = |dst: &mut String, c: char| match c {
        '<' => dst.push_str("<<"),
        '>' => dst.push_str(">>"),
        _ => dst.push(c),
    };
    while i < title_chars.len() {
        if i + plen <= lower_chars.len()
            && lower_chars.get(i..i + plen) == Some(pat_chars.as_slice())
        {
            matched = true;
            out.push_str("<b><colorstyle -46>");
            for &ch in title_chars.get(i..i + plen).unwrap_or(&[]) {
                push_fmt(&mut out, ch);
            }
            out.push_str("</></>");
            i += plen;
        } else {
            if let Some(&ch) = title_chars.get(i) {
                push_fmt(&mut out, ch);
            }
            i += 1;
        }
    }
    matched.then_some(out)
}

pub(super) fn format_help_items(req_id: &str, raw_pattern: &str, hits: &[HelpHit]) -> String {
    let mut out = String::new();
    let rid = esc(req_id);
    for hit in hits {
        out.push_str("<app:item type=\"Help\" requestId=\"");
        out.push_str(&rid);
        out.push_str("\">");
        if let Some(fmt) = highlight_title(&hit.title, raw_pattern) {
            out.push_str("<app:presentationFmt>");
            out.push_str(&esc(&fmt).replace("&quot;", "\""));
            out.push_str("</app:presentationFmt>");
        } else {
            out.push_str("<app:presentation>");
            out.push_str(&esc(&hit.title).replace("&quot;", "\""));
            out.push_str("</app:presentation>");
        }
        out.push_str("<app:value xsi:type=\"xs:string\">");
        out.push_str(&esc(&hit.url).replace("&quot;", "\""));
        out.push_str("</app:value></app:item>");
    }
    out
}

pub(super) fn parse_gs_query_help(body: &[u8]) -> Option<(String, String)> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    let id = text
        .split_once("<app:id>")
        .and_then(|(_, r)| r.split_once("</app:id>"))
        .map(|(v, _)| v.trim().to_owned())
        .filter(|s| !s.is_empty())?;
    for part in text.split("<app:item ").skip(1) {
        let Some((attrs, _)) = part.split_once('>') else {
            continue;
        };
        if attrs.contains("type=\"Help\"")
            && let Some(req_id) = attrs
                .split_once("requestId=\"")
                .and_then(|(_, r)| r.split_once('"'))
                .map(|(v, _)| v.to_owned())
        {
            return Some((id, req_id));
        }
    }
    None
}

pub(super) fn parse_gs_fetch_id(body: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    text.split_once("<app:id>")
        .and_then(|(_, r)| r.split_once("</app:id>"))
        .map(|(v, _)| v.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub(super) fn splice_help_items(
    resp_body: &[u8],
    req_id: &str,
    items_xml: &str,
) -> Option<Vec<u8>> {
    if items_xml.is_empty() {
        return None;
    }
    let text = std::str::from_utf8(resp_body).ok()?;
    let sentinel = format!(
        "<app:item type=\"Help\" requestId=\"{}\"><app:value xsi:type=\"v8:UUID\">{END_MARKER}</app:value></app:item>",
        esc(req_id)
    );
    let pos = text.find(&sentinel)?;
    let (head, tail) = text.split_at(pos);
    let mut out = String::with_capacity(text.len() + items_xml.len());
    out.push_str(head);
    out.push_str(items_xml);
    out.push_str(tail);
    Some(out.into_bytes())
}

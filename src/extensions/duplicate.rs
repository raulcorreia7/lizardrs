use crate::extension::Extension;
use crate::model::{FileInformation, SourceToken};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;

const SAMPLE_SIZE: usize = 31;
const COLLAPSE_REPEAT_TOKENS: usize = 20;
const DEFAULT_MIN_DUPLICATE_TOKENS: usize = 70;

#[derive(Clone, Debug)]
struct HashNode {
    hash: String,
    start_line: i64,
    end_line: i64,
}

#[derive(Clone, Debug)]
struct Node {
    hash: String,
    start_line: i64,
    end_line: i64,
    file_index: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeSnippet {
    pub file_name: String,
    pub start_line: i64,
    pub end_line: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DuplicateReport {
    pub blocks: Vec<Vec<CodeSnippet>>,
    pub duplicate_rate: f64,
    pub unique_rate: f64,
}

#[derive(Default)]
pub struct Duplicate {
    report: Mutex<DuplicateReport>,
}

impl Extension for Duplicate {
    fn name(&self) -> &str {
        "duplicate"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn cross_file(&self, files: &mut Vec<FileInformation>) {
        *self.report.lock().expect("duplicate report lock") = detect_duplicates(files);
    }

    fn print_result(&self) {
        let report = self.report.lock().expect("duplicate report lock");
        println!("Duplicates");
        println!("===================================");
        for block in &report.blocks {
            println!("Duplicate block:");
            println!("--------------------------");
            for snippet in block {
                println!(
                    "{}:{} ~ {}",
                    snippet.file_name, snippet.start_line, snippet.end_line
                );
            }
            println!("^^^^^^^^^^^^^^^^^^^^^^^^^^");
            println!();
        }
        println!("Total duplicate rate: {:.2}%", report.duplicate_rate * 100.0);
        println!("Total unique rate: {:.2}%", report.unique_rate * 100.0);
    }
}

pub fn detect_duplicates(files: &[FileInformation]) -> DuplicateReport {
    detect_duplicates_with_threshold(files, DEFAULT_MIN_DUPLICATE_TOKENS)
}

pub fn detect_duplicates_with_threshold(
    files: &[FileInformation],
    min_duplicate_tokens: usize,
) -> DuplicateReport {
    let mut nodes = Vec::new();
    let mut boundaries = BTreeSet::new();
    for (file_index, file) in files.iter().enumerate() {
        boundaries.insert(nodes.len());
        for node in hash_nodes(&file.tokens) {
            nodes.push(Node {
                hash: node.hash,
                start_line: node.start_line,
                end_line: node.end_line,
                file_index,
            });
        }
    }
    boundaries.insert(nodes.len());

    let mut finder = DuplicateFinder::new(
        &nodes,
        boundaries,
        min_duplicate_tokens,
        SAMPLE_SIZE,
        COLLAPSE_REPEAT_TOKENS,
    );
    let duplicates = finder.find_start_and_ends();
    let blocks = duplicates
        .into_iter()
        .map(|sequence| {
            sequence
                .into_iter()
                .map(|(start, end)| CodeSnippet {
                    file_name: files[nodes[start].file_index].filename.clone(),
                    start_line: nodes[start].start_line,
                    end_line: nodes[end].end_line,
                })
                .collect()
        })
        .collect();
    DuplicateReport {
        blocks,
        duplicate_rate: finder.duplicate_rate(),
        unique_rate: finder.unique_rate(),
    }
}

#[derive(Clone)]
struct UnifiedRecord {
    token: String,
    line: i64,
    counts_as_data: bool,
}

struct Sequence {
    hash: String,
    start_line: i64,
    end_line: i64,
}

struct Normalizer {
    token_register: BTreeMap<String, String>,
    scope_stack: Vec<BTreeSet<String>>,
    unified_tokens: Vec<UnifiedRecord>,
    previous_token: Option<String>,
    token_before_previous: Option<String>,
    expect_designator_value: bool,
    data_count: i64,
}

impl Normalizer {
    fn new() -> Self {
        Self {
            token_register: BTreeMap::new(),
            scope_stack: vec![BTreeSet::new()],
            unified_tokens: Vec::new(),
            previous_token: None,
            token_before_previous: None,
            expect_designator_value: false,
            data_count: 0,
        }
    }

    fn enqueue(&mut self, token: &SourceToken) {
        if self.unified_tokens.len() >= SAMPLE_SIZE
            && self.unified_tokens[self.unified_tokens.len() - SAMPLE_SIZE].counts_as_data
        {
            self.data_count -= 1;
        }
        let text = token.text.as_str();
        let is_designator = self.is_designator(text);
        let counts_as_data = is_constant(text) || is_designator || self.expect_designator_value;
        if counts_as_data {
            self.data_count += 1;
        }
        let unified = if self.data_count <= (SAMPLE_SIZE as i64) / 5 {
            self.unified_token(text)
        } else {
            text.to_owned()
        };
        self.unified_tokens.push(UnifiedRecord {
            token: unified,
            line: token.line,
            counts_as_data,
        });
        if is_designator {
            self.expect_designator_value = true;
        } else if self.expect_designator_value && text != "=" {
            self.expect_designator_value = false;
        }
        self.token_before_previous = self.previous_token.clone();
        self.previous_token = Some(text.to_owned());
    }

    fn is_designator(&self, token: &str) -> bool {
        token.chars().next().is_some_and(|character| character.is_alphabetic())
            && self.previous_token.as_deref() == Some(".")
            && matches!(self.token_before_previous.as_deref(), Some("{") | Some(","))
    }

    fn unified_token(&mut self, token: &str) -> String {
        if matches!(self.previous_token.as_deref(), Some(".") | Some("->")) {
            return token.to_owned();
        }
        if token == "-" {
            return "+".to_owned();
        }
        if is_constant(token) {
            return "1".to_owned();
        }
        if token.chars().next().is_some_and(|character| character.is_alphabetic()) {
            if !self.token_register.contains_key(token) {
                let identifier = format!(
                    "v{}",
                    self.scope_stack.last().map_or(0, BTreeSet::len)
                );
                self.token_register.insert(token.to_owned(), identifier);
                self.scope_stack
                    .last_mut()
                    .expect("scope stack is never empty")
                    .insert(token.to_owned());
            }
            return self.token_register[token].clone();
        }
        token.to_owned()
    }

    fn open_scope(&mut self) {
        self.scope_stack.push(BTreeSet::new());
    }

    fn close_scope(&mut self) {
        if self.scope_stack.len() > 1 {
            let scope = self.scope_stack.pop().expect("scope stack is not empty");
            for identifier in scope {
                self.token_register.remove(&identifier);
            }
        }
    }

    fn samples(self) -> Vec<HashNode> {
        let mut buffer = VecDeque::<Sequence>::new();
        let mut nodes = Vec::new();
        for record in self.unified_tokens {
            buffer.push_back(Sequence {
                hash: String::new(),
                start_line: record.line,
                end_line: record.line,
            });
            for sequence in &mut buffer {
                sequence.hash.push_str(&record.token);
                sequence.end_line = record.line;
            }
            if buffer.len() > SAMPLE_SIZE {
                let sequence = buffer.pop_front().expect("sample buffer is not empty");
                nodes.push(HashNode {
                    hash: sequence.hash,
                    start_line: sequence.start_line,
                    end_line: sequence.end_line,
                });
            }
        }
        nodes
    }
}

fn is_constant(token: &str) -> bool {
    token
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_digit() || matches!(character, '\'' | '"'))
}

fn hash_nodes(tokens: &[SourceToken]) -> Vec<HashNode> {
    let mut normalizer = Normalizer::new();
    for token in tokens {
        normalizer.enqueue(token);
        match token.text.as_str() {
            "{" => normalizer.open_scope(),
            "}" => normalizer.close_scope(),
            _ => {}
        }
    }
    normalizer.samples()
}

struct DuplicateFinder<'a> {
    nodes: &'a [Node],
    boundaries: BTreeSet<usize>,
    sorted_boundaries: Vec<usize>,
    covered_duplicates: BTreeMap<usize, Vec<(usize, usize)>>,
    hashed_node_indices: BTreeMap<String, Vec<usize>>,
    hash_order: Vec<String>,
    duplicate_token_count: usize,
    min_duplicate_tokens: usize,
    sample_size: usize,
}

impl<'a> DuplicateFinder<'a> {
    fn new(
        nodes: &'a [Node],
        boundaries: BTreeSet<usize>,
        min_duplicate_tokens: usize,
        sample_size: usize,
        collapse_repeat_tokens: usize,
    ) -> Self {
        let mut hashed_node_indices = BTreeMap::<String, Vec<usize>>::new();
        let mut hash_order = Vec::new();
        let mut recent = VecDeque::new();
        for (index, node) in nodes.iter().enumerate() {
            if boundaries.contains(&index) {
                recent = (0..collapse_repeat_tokens)
                    .map(|_| String::new())
                    .collect();
            }
            if !recent.contains(&node.hash) {
                if !hashed_node_indices.contains_key(&node.hash) {
                    hash_order.push(node.hash.clone());
                }
                hashed_node_indices
                    .entry(node.hash.clone())
                    .or_default()
                    .push(index);
            }
            recent.push_back(node.hash.clone());
            if recent.len() > collapse_repeat_tokens {
                recent.pop_front();
            }
        }
        let sorted_boundaries = boundaries.iter().copied().collect();
        Self {
            nodes,
            boundaries,
            sorted_boundaries,
            covered_duplicates: BTreeMap::new(),
            hashed_node_indices,
            hash_order,
            duplicate_token_count: 0,
            min_duplicate_tokens: min_duplicate_tokens * 2,
            sample_size,
        }
    }

    fn find_start_and_ends(&mut self) -> Vec<Vec<(usize, usize)>> {
        let mut duplicates = Vec::new();
        let nodes = self.nodes;
        let mut scope = InvolvingScope::new(nodes, self.boundaries.clone());
        let hash_order = self.hash_order.clone();
        for (group_index, hash) in hash_order.iter().enumerate() {
            if self.boundaries.contains(&group_index) {
                scope = InvolvingScope::new(nodes, self.boundaries.clone());
            }
            let same = self.hashed_node_indices[hash].clone();
            let before_same: BTreeSet<isize> = same
                .iter()
                .map(|index| *index as isize - self.sample_size as isize)
                .collect();
            for duplicate in scope.same_beginning(&same, &before_same) {
                let token_count = duplicate.len()
                    * (duplicate[0].1 - duplicate[0].0 + self.sample_size);
                if token_count >= self.min_duplicate_tokens {
                    self.add_duplicate_ranges(&duplicate);
                    duplicates.push(duplicate);
                }
            }
        }
        self.duplicate_token_count = self
            .covered_duplicates
            .values()
            .map(|intervals| merged_token_count(intervals))
            .sum();
        duplicates
    }

    fn add_duplicate_ranges(&mut self, duplicate: &[(usize, usize)]) {
        for (start, end) in duplicate {
            let boundary_index = self
                .sorted_boundaries
                .partition_point(|boundary| *boundary <= *start)
                - 1;
            let boundary_start = self.sorted_boundaries[boundary_index];
            self.covered_duplicates
                .entry(boundary_index)
                .or_default()
                .push((start - boundary_start, end - boundary_start + self.sample_size));
        }
    }

    fn duplicate_rate(&self) -> f64 {
        let denominator = self.nodes.len()
            + (self.boundaries.len().saturating_sub(1)) * (self.sample_size - 2);
        if denominator == 0 {
            0.0
        } else {
            self.duplicate_token_count as f64 / denominator as f64
        }
    }

    fn unique_rate(&self) -> f64 {
        if self.nodes.is_empty() {
            0.0
        } else {
            self.hashed_node_indices.len() as f64 / self.nodes.len() as f64
        }
    }
}

struct InvolvingScope<'a> {
    nodes: &'a [Node],
    boundaries: BTreeSet<usize>,
    current_file_duplicates: Vec<Vec<(usize, usize)>>,
    dup_starts: BTreeSet<isize>,
}

impl<'a> InvolvingScope<'a> {
    fn new(nodes: &'a [Node], boundaries: BTreeSet<usize>) -> Self {
        Self {
            nodes,
            boundaries,
            current_file_duplicates: Vec::new(),
            dup_starts: BTreeSet::new(),
        }
    }

    fn same_beginning(
        &mut self,
        same: &[usize],
        before_same: &BTreeSet<isize>,
    ) -> Vec<Vec<(usize, usize)>> {
        let new_starts: Vec<usize> = same
            .iter()
            .copied()
            .filter(|index| !self.dup_starts.contains(&(*index as isize)))
            .collect();
        self.dup_starts.extend(before_same.iter().copied());
        if new_starts.len() <= 1 {
            return Vec::new();
        }
        let mut result = Vec::new();
        for duplicate in self.duplicate_sequences(&new_starts) {
            self.current_file_duplicates.push(duplicate.clone());
            result.push(duplicate);
        }
        result
    }

    fn duplicate_sequences(&mut self, same: &[usize]) -> Vec<Vec<(usize, usize)>> {
        let sequences: Vec<(usize, usize)> = same.iter().map(|index| (*index, *index)).collect();
        let mut queues = VecDeque::from([sequences]);
        let mut result = Vec::new();
        while let Some(sequences) = queues.pop_front() {
            if self.full_inclusive_sequences(&sequences) {
                continue;
            }
            let mut nexts: Vec<(usize, usize)> = sequences
                .iter()
                .filter_map(|(start, end)| {
                    let next = end + 1;
                    (!self.boundaries.contains(&next)
                        && !self.dup_starts.contains(&(next as isize)))
                    .then_some((*start, next))
                })
                .collect();
            nexts.sort_by(|left, right| {
                self.nodes[left.1]
                    .hash
                    .cmp(&self.nodes[right.1].hash)
            });
            let mut full_duplicate_stopped = nexts.len() < sequences.len();
            let mut index = 0;
            while index < nexts.len() {
                let hash = &self.nodes[nexts[index].1].hash;
                let mut end = index + 1;
                while end < nexts.len() && self.nodes[nexts[end].1].hash == *hash {
                    end += 1;
                }
                if end - index > 1 {
                    queues.push_back(nexts[index..end].to_vec());
                } else {
                    full_duplicate_stopped = true;
                }
                index = end;
            }
            if full_duplicate_stopped {
                result.push(sequences);
            }
        }
        result
    }

    fn full_inclusive_sequences(&self, sequences: &[(usize, usize)]) -> bool {
        self.current_file_duplicates.iter().any(|duplicate| {
            duplicate.len() == sequences.len()
                && duplicate[0].0 <= sequences[0].0
                && duplicate[0].1 >= sequences[0].1
        })
    }
}

fn merged_token_count(intervals: &[(usize, usize)]) -> usize {
    if intervals.is_empty() {
        return 0;
    }
    let mut intervals = intervals.to_vec();
    intervals.sort();
    let (mut start, mut end) = intervals[0];
    let mut token_count = 0;
    for (current_start, current_end) in intervals.into_iter().skip(1) {
        if current_start <= end {
            end = end.max(current_end);
        } else {
            token_count += end - start;
            start = current_start;
            end = current_end;
        }
    }
    token_count + end - start
}

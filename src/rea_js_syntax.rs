use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::Expression};
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use serde_json::{Value, json};

struct Index {
    lines: Vec<usize>,
    items: Vec<Value>,
    total: usize,
    skip: usize,
}

impl Index {
    fn record(&mut self, kind: &str, span: Span, name: &str) {
        self.total += 1;
        if self.total <= self.skip || self.items.len() >= super::MAX_ITEMS {
            return;
        }
        let start = span.start as usize;
        let end = span.end as usize;
        let line = self.lines.partition_point(|&i| i <= start);
        let last = self.lines.partition_point(|&i| i < end);
        let name_truncated = name.chars().nth(160).is_some();
        let name = name.chars().take(160).collect::<String>();
        self.items
            .push(json!({"kind":kind,"name":name,"name_truncated":name_truncated,"line":line,"end_line":last,
            "start_byte":start,"end_byte":end}));
    }
}

impl<'a> Visit<'a> for Index {
    fn enter_node(&mut self, node: AstKind<'a>) {
        match node {
            AstKind::Function(f) => {
                if let Some(id) = &f.id {
                    self.record("function", f.span, id.name.as_str());
                }
            }
            AstKind::VariableDeclarator(v)
                if matches!(
                    v.init,
                    Some(
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    )
                ) =>
            {
                if let Some(name) = v.id.get_identifier_name() {
                    self.record("function_binding", v.span, name.as_str());
                }
            }
            AstKind::Class(c) => {
                if let Some(id) = &c.id {
                    self.record("class", c.span, id.name.as_str());
                }
            }
            AstKind::MethodDefinition(m) => {
                if let Some(name) = m.key.static_name() {
                    self.record("method", m.span, &name);
                }
            }
            AstKind::ImportDeclaration(i) => self.record("import", i.span, i.source.value.as_str()),
            AstKind::ImportExpression(i) => {
                if let Expression::StringLiteral(s) = &i.source {
                    self.record("dynamic_import", i.span, s.value.as_str());
                }
            }
            AstKind::CallExpression(c) => {
                if let Expression::Identifier(id) = &c.callee {
                    if id.name == "require" {
                        if let Some(oxc_ast::ast::Argument::StringLiteral(s)) = c.arguments.first()
                        {
                            self.record("require", c.span, s.value.as_str());
                        }
                    }
                }
            }
            AstKind::ExportAllDeclaration(e) => self.record("reexport", e.span, e.source.value.as_str()),
            AstKind::ExportNamedDeclaration(e) if e.source.is_some() => {
                if let Some(source) = &e.source { self.record("reexport", e.span, source.value.as_str()); }
            }
            AstKind::ExportNamedDeclaration(_) | AstKind::ExportDefaultDeclaration(_) => {
                let span = node.span();
                self.record("export", span, "export");
            }
            _ => {}
        }
    }
}

fn parse(source: &str, ty: SourceType, skip: usize, selected: Option<(usize, usize)>) -> Value {
    let allocator = Allocator::default();
    let result = Parser::new(&allocator, source, ty).parse();
    if result.panicked || !result.errors.is_empty() {
        return json!({"error":"Invalid or unsupported syntax","diagnostics":result.errors.len()});
    }
    let mut index = Index {
        lines: std::iter::once(0)
            .chain(source.match_indices('\n').map(|(i, _)| i + 1))
            .collect(),
        items: Vec::new(),
        total: 0,
        skip,
    };
    index.visit_program(&result.program);
    for comment in &result.program.comments {
        let text = comment.span.source_text(source);
        if (text.starts_with("//#") || text.starts_with("//@"))
            && text.contains("sourceMappingURL=")
        {
            index.record("source_map_comment", comment.span, text);
        }
    }
    if let Some((item, offset)) = selected.and_then(|(i, offset)| index.items.get_mut(i).map(|item| (item, offset))) {
        let semantics = oxc_semantic::SemanticBuilder::new().build(&result.program);
        let semantic = semantics.semantic;
        let mut ids = semantic.scoping().symbol_ids().filter(|&id| {
            let span = semantic.symbol_declaration(id).kind().span();
            item["start_byte"] == span.start && item["end_byte"] == span.end
        });
        if let Some(id) = ids.next().filter(|_| ids.next().is_none()) {
            let mut refs = Vec::new();
            let mut total = 0usize;
            for reference in semantic.symbol_references(id) {
                total += 1;
                if total <= offset || refs.len() == super::REF_PAGE {
                    continue;
                }
                let span = semantic.reference_span(reference);
                let line = index.lines.partition_point(|&i| i <= span.start as usize);
                let column = source[index.lines[line - 1]..span.start as usize].chars().count() + 1;
                let kind = match semantic.nodes().parent_kind(reference.node_id()) {
                    AstKind::CallExpression(call) if call.callee.span() == span => "call",
                    AstKind::NewExpression(call) if call.callee.span() == span => "construct",
                    _ if reference.flags().is_read_write() => "read_write",
                    _ if reference.is_write() => "write",
                    _ => "reference",
                };
                refs.push(
                    json!({"line":line,"column":column,"start_byte":span.start,"end_byte":span.end,"kind":kind}),
                );
            }
            refs.sort_by_key(|r| r["start_byte"].as_u64());
            item["reference_start"] = json!(offset);
            item["references"] = Value::Array(refs);
            item["reference_count"] = json!(total);
            item["references_truncated"] = json!(total > super::REF_PAGE);
        }
    }
    json!({"items":index.items,"count":index.total,"truncated":index.total > skip + super::MAX_ITEMS})
}

pub(super) fn inspect(
    source: &str,
    extension: &str,
    skip: usize,
    selected: Option<(usize, usize)>,
) -> Result<Value, String> {
    let ty = SourceType::from_path(format!("source.{}", extension.to_ascii_lowercase()))
        .map_err(|e| e.to_string())?;
    if source.len() > 256 * 1024
        || source.split([';', '{', '}', ',']).any(|s| {
            s.len() > 4096 || s.bytes().filter(|b| b"+-*/!?&|^~=.%".contains(b)).count() > 192
        })
    {
        return Ok(json!({"skipped":"Syntax inspection size or expression limit exceeded"}));
    }
    let mut depth = 0usize;
    for byte in source.bytes() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > 96 {
            return Ok(json!({"skipped":"Syntax nesting limit exceeded"}));
        }
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn_scoped(scope, || parse(source, ty, skip, selected))
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "Syntax inspection failed".to_owned())
    })
}

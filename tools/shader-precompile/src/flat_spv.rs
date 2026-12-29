use naga::{Arena, Block, Expression, ShaderStage, Statement};
use std::collections::BTreeMap;

pub(super) fn compact_vertex_fields(module: &mut naga::Module) {
    for entry in &mut module.entry_points {
        if entry.stage == ShaderStage::Vertex {
            share_field_accesses(&entry.function.body, &mut entry.function.expressions);
        }
    }
    naga::compact::compact(module, naga::compact::KeepUnused::Yes);
}

fn share_field_accesses(block: &Block, expressions: &mut Arena<Expression>) {
    // Naga emits a separate extraction of e.g. `i.clip` for each component.
    // Reuse only earlier projections in this block. Separate loads have distinct root handles.
    let mut fields = BTreeMap::new();
    for statement in block.iter() {
        match statement {
            Statement::Emit(range) => {
                for handle in range.clone() {
                    let Expression::AccessIndex { base, index } = expressions[handle] else {
                        continue;
                    };
                    let Expression::AccessIndex {
                        base: root,
                        index: field,
                    } = expressions[base]
                    else {
                        continue;
                    };
                    let base = *fields.entry((root, field)).or_insert(base);
                    expressions[handle] = Expression::AccessIndex { base, index };
                }
            }
            Statement::If { accept, reject, .. } => {
                share_field_accesses(accept, expressions);
                share_field_accesses(reject, expressions);
            }
            _ => {}
        }
    }
}

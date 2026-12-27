use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU32,
};

type Path<'a> = Vec<Option<&'a str>>;

#[derive(Default)]
struct Sample {
    types: BTreeSet<&'static str>,
    arrays: usize,
    items: usize,
}

pub fn observed_shape(value: &Value, paths: NonZeroU32) -> Value {
    let mut schema = BTreeMap::new();
    let mut path = vec![];
    let mut nodes = 0;
    let complete = walk(
        value,
        &mut path,
        &mut schema,
        paths.get() as usize,
        &mut nodes,
    );
    let mut collections = vec![];
    let mut scalars = vec![];
    for (path, sample) in &schema {
        if sample.arrays != 0 {
            collections.push(json!({"path":path,"arrays":sample.arrays,"items":sample.items}));
        }
        if !sample.types.is_empty() {
            scalars.push(json!({"path":path,"types":sample.types}));
        }
    }
    json!({"coverage":"observed_sample_only","candidate_collections":collections,"scalar_paths":scalars,
        "stats":{"visited":nodes,"paths":schema.len()},"truncated":!complete})
}

fn walk<'a>(
    value: &'a Value,
    path: &mut Path<'a>,
    schema: &mut BTreeMap<Path<'a>, Sample>,
    limit: usize,
    nodes: &mut usize,
) -> bool {
    if schema.len() == limit && !schema.contains_key(path) {
        return false;
    }
    *nodes += 1;
    let sample = schema.entry(path.clone()).or_default();
    match value {
        Value::Object(fields) => fields.iter().all(|(key, value)| {
            path.push(Some(key));
            let done = walk(value, path, schema, limit, nodes);
            path.pop();
            done
        }),
        Value::Array(values) => {
            sample.arrays += 1;
            sample.items += values.len();
            path.push(None);
            let done = values
                .iter()
                .all(|value| walk(value, path, schema, limit, nodes));
            path.pop();
            done
        }
        scalar => {
            sample.types.insert(match scalar {
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                _ => "null",
            });
            true
        }
    }
}

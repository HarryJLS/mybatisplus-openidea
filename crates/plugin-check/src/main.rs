//! Build-time component verification against the pinned upstream WIT.
//! This does not instantiate a full OpenIDEA host or simulate UI/LSP behavior.
use anyhow::{Context, Result, bail};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
use wit_parser::{
    Function, Handle, Resolve, Type, TypeDefKind, TypeId, TypeOwner, WorldItem,
    decoding::{DecodedWasm, decode},
};

struct Shapes<'a> {
    resolve: &'a Resolve,
    cache: HashMap<TypeId, String>,
    visiting: HashSet<TypeId>,
}

impl<'a> Shapes<'a> {
    fn new(resolve: &'a Resolve) -> Self {
        Self { resolve, cache: HashMap::new(), visiting: HashSet::new() }
    }

    fn optional(&mut self, ty: Option<Type>) -> Result<String> {
        ty.map(|t| self.ty(t)).transpose().map(|t| t.unwrap_or_else(|| "_".into()))
    }

    fn ty(&mut self, ty: Type) -> Result<String> {
        let Type::Id(id) = ty else {
            return Ok(format!("{ty:?}"));
        };
        if let Some(shape) = self.cache.get(&id) {
            return Ok(shape.clone());
        }
        if !self.visiting.insert(id) {
            bail!("recursive WIT type");
        }
        let def = &self.resolve.types[id];
        let shape = match &def.kind {
            TypeDefKind::Type(inner) => self.ty(*inner)?,
            TypeDefKind::Resource => {
                let owner = match def.owner {
                    TypeOwner::Interface(id) => self.resolve.id_of(id).context("unnamed resource interface")?,
                    _ => bail!("resource outside a named interface"),
                };
                format!("resource({owner}/{})", def.name.as_deref().context("unnamed resource")?)
            }
            TypeDefKind::Handle(Handle::Own(id)) => format!("own({})", self.ty(Type::Id(*id))?),
            TypeDefKind::Handle(Handle::Borrow(id)) => format!("borrow({})", self.ty(Type::Id(*id))?),
            TypeDefKind::Record(record) => {
                let fields = record
                    .fields
                    .iter()
                    .map(|f| Ok(format!("{:?}:{}", f.name, self.ty(f.ty)?)))
                    .collect::<Result<Vec<_>>>()?;
                format!("record({})", fields.join(","))
            }
            TypeDefKind::Variant(variant) => {
                let cases = variant
                    .cases
                    .iter()
                    .map(|c| Ok(format!("{:?}:{}", c.name, self.optional(c.ty)?)))
                    .collect::<Result<Vec<_>>>()?;
                format!("variant({})", cases.join(","))
            }
            TypeDefKind::Enum(en) => format!("enum({:?})", en.cases.iter().map(|c| &c.name).collect::<Vec<_>>()),
            TypeDefKind::Flags(flags) => {
                format!("flags({:?})", flags.flags.iter().map(|f| &f.name).collect::<Vec<_>>())
            }
            TypeDefKind::Tuple(tuple) => {
                format!("tuple({})", tuple.types.iter().map(|t| self.ty(*t)).collect::<Result<Vec<_>>>()?.join(","))
            }
            TypeDefKind::Option(ty) => format!("option({})", self.ty(*ty)?),
            TypeDefKind::Result(result) => {
                format!("result({},{})", self.optional(result.ok)?, self.optional(result.err)?)
            }
            TypeDefKind::List(ty) => format!("list({})", self.ty(*ty)?),
            TypeDefKind::Map(key, value) => format!("map({},{})", self.ty(*key)?, self.ty(*value)?),
            TypeDefKind::FixedLengthList(ty, len) => format!("fixed-list({},{len})", self.ty(*ty)?),
            TypeDefKind::Future(ty) => format!("future({})", self.optional(*ty)?),
            TypeDefKind::Stream(ty) => format!("stream({})", self.optional(*ty)?),
            TypeDefKind::Unknown => bail!("unknown WIT type"),
        };
        self.visiting.remove(&id);
        self.cache.insert(id, shape.clone());
        Ok(shape)
    }

    fn function(&mut self, function: &Function) -> Result<String> {
        let params = function
            .params
            .iter()
            .map(|p| Ok(format!("{:?}:{}", p.name, self.ty(p.ty)?)))
            .collect::<Result<Vec<_>>>()?;
        Ok(format!("({})->{}", params.join(","), self.optional(function.result)?))
    }
}

fn compare_functions(
    actual: &Function,
    expected: &Function,
    actual_shapes: &mut Shapes<'_>,
    expected_shapes: &mut Shapes<'_>,
) -> Result<()> {
    if std::mem::discriminant(&actual.kind) != std::mem::discriminant(&expected.kind)
        || actual_shapes.function(actual)? != expected_shapes.function(expected)?
    {
        bail!("WIT function signatures disagree for {}", actual.name);
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let component = PathBuf::from(args.next().context("usage: plugin-check component.wasm sdk/wit")?);
    let wit = PathBuf::from(args.next().context("missing SDK WIT directory")?);
    let bytes = std::fs::read(&component)?;
    if bytes.get(..8) != Some(&b"\0asm\x0d\0\x01\0"[..]) {
        bail!("file is not a WebAssembly component");
    }
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all()).validate_all(&bytes)?;
    let DecodedWasm::Component(actual, world_id) = decode(&bytes)? else {
        bail!("expected a component, not a WIT package");
    };
    let mut expected = Resolve::default();
    let (package, _) = expected.push_dir(wit)?;
    let mut allowed = HashSet::new();
    for world in ["plugin", "plugin-indexing", "plugin-views"] {
        let id = expected.packages[package].worlds[world];
        allowed.extend(expected.worlds[id].imports.values().filter_map(|item| match item {
            WorldItem::Interface { id, .. } => expected.id_of(*id),
            _ => None,
        }));
    }
    let mut imports = Vec::new();
    let mut actual_shapes = Shapes::new(&actual);
    let mut expected_shapes = Shapes::new(&expected);
    for item in actual.worlds[world_id].imports.values() {
        let WorldItem::Interface { id, .. } = item else {
            bail!("unexpected non-interface import");
        };
        let name = actual.id_of(*id).context("unnamed component import")?;
        if !allowed.contains(&name) && !name.starts_with("wasi:") {
            bail!("host does not provide import {name}");
        }
        if name.starts_with("openidea:") {
            let iface = &actual.interfaces[*id];
            let expected_id =
                expected.packages[package].interfaces[iface.name.as_deref().context("unnamed SDK interface")?];
            for function in iface.functions.keys() {
                if !expected.interfaces[expected_id].functions.contains_key(function) {
                    bail!("host does not provide function {name}.{function}");
                }
                compare_functions(
                    &iface.functions[function],
                    &expected.interfaces[expected_id].functions[function],
                    &mut actual_shapes,
                    &mut expected_shapes,
                )?;
            }
        }
        imports.push(name);
    }
    let exports: HashSet<_> = actual.worlds[world_id]
        .exports
        .values()
        .filter_map(|item| match item {
            WorldItem::Interface { id, .. } => actual.id_of(*id),
            _ => None,
        })
        .collect();
    for required in ["lifecycle", "commands", "event-handler", "document-indexer", "view-provider"] {
        let id = expected.packages[package].interfaces[required];
        let name = expected.id_of(id).unwrap();
        if !exports.contains(&name) {
            bail!("missing required export {name}");
        }
        let actual_id = actual.worlds[world_id]
            .exports
            .values()
            .find_map(|item| match item {
                WorldItem::Interface { id, .. } if actual.id_of(*id).as_deref() == Some(&name) => Some(*id),
                _ => None,
            })
            .unwrap();
        for function in expected.interfaces[id].functions.keys() {
            if !actual.interfaces[actual_id].functions.contains_key(function) {
                bail!("missing required export function {name}.{function}");
            }
            compare_functions(
                &actual.interfaces[actual_id].functions[function],
                &expected.interfaces[id].functions[function],
                &mut actual_shapes,
                &mut expected_shapes,
            )?;
        }
    }
    // Resolve::merge's nested TypeId comparison is intentionally incomplete.
    // Shapes above compare the actual structures, including results and records.
    println!(
        "Validated component: {} bytes, {} imports, {} exports; OpenIDEA API 1.22",
        bytes.len(),
        imports.len(),
        exports.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn function(resolve: &Resolve) -> &Function {
        &resolve.interfaces.iter().find(|(_, i)| i.name.as_deref() == Some("api")).unwrap().1.functions["run"]
    }

    #[test]
    fn incompatible_nested_result_types_are_rejected() {
        let mut actual = Resolve::default();
        actual.push_str("actual.wit", "package test:p; interface api { run: func() -> result<u32, string>; }").unwrap();
        let mut expected = Resolve::default();
        expected
            .push_str("expected.wit", "package test:p; interface api { run: func() -> result<_, string>; }")
            .unwrap();
        assert!(
            compare_functions(
                function(&actual),
                function(&expected),
                &mut Shapes::new(&actual),
                &mut Shapes::new(&expected)
            )
            .is_err()
        );
    }

    #[test]
    fn record_field_types_are_checked_and_aliases_are_resolved() {
        let mut actual = Resolve::default();
        actual
            .push_str("actual.wit", "package test:p; interface api { record item { value: u32 } run: func(x: item); }")
            .unwrap();
        let mut expected = Resolve::default();
        expected
            .push_str(
                "expected.wit",
                "package test:p; interface api { type num = u32; record item { value: num } run: func(x: item); }",
            )
            .unwrap();
        assert!(
            compare_functions(
                function(&actual),
                function(&expected),
                &mut Shapes::new(&actual),
                &mut Shapes::new(&expected)
            )
            .is_ok()
        );
        let mut wrong = Resolve::default();
        wrong
            .push_str(
                "wrong.wit",
                "package test:p; interface api { record item { value: string } run: func(x: item); }",
            )
            .unwrap();
        assert!(
            compare_functions(function(&actual), function(&wrong), &mut Shapes::new(&actual), &mut Shapes::new(&wrong))
                .is_err()
        );
    }
}

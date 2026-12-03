//! Classification: every bound function gets a [`Plan`], from ordered rules
//! (first match wins). Only `Plan::Method` is emitted; everything else stays
//! reachable through `sys` and is listed in `coverage.txt`.

use crate::{
    headers::Headers,
    parse::{Bindings, CType, Function},
    tables::{Access, CrateOwnedKind, ParamKind, RETAINED_TYPES, ReturnKeyword, Returns, Tables},
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Skip(String),
    Raw(String),
    Manual(String),
    Method(Method),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub c_name: String,
    /// Rust name of the method or function.
    pub name: String,
    /// The widget class of the receiver (`obj`, `label`, ...), if any.
    pub class: Option<String>,
    pub shape: Shape,
    pub params: Vec<ParamPlan>,
    pub ret: RetPlan,
    pub doc: String,
}

/// Where the wrapper goes (emission rule of the design, 4.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    /// `lv_<w>_create(parent)`: `W::create` and `W::create_owned`, through
    /// the parent's `ObjMut` when the table says exclusive, through a view
    /// of it when it says shared. `custom_base` is true when the audit
    /// proved the C function plain (`plain_create` of `access.toml`): the
    /// widget then implements `CustomBase`.
    Create { exclusive: bool, custom_base: bool },
    /// Shared call on a view: `&self`.
    View,
    /// Exclusive call on an object: `ObjMut<'_, W>`, `self` if it consumes.
    ObjMut { consumes: bool },
    /// Shared call without an object: `&self` on `Lvgl`.
    LvglShared,
    /// Exclusive call without an object: `&mut self` on `Lvgl`.
    LvglExclusive,
    /// Pure or ISR-safe: a free function, no token.
    Free,
    /// A call on a mutable style (`lv_style_*(lv_style_t *, ...)`):
    /// `&mut self` on `StyleMut`, which holds exclusive access.
    Style,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParamPlan {
    /// Passed as is: a primitive type (`i32`, `core::ffi::c_int`, ...).
    Scalar { name: String, ty: String },
    /// An enum or flags newtype; `c_type` is the bindgen alias.
    Enum { name: String, c_type: String },
    /// A plain-data struct by value (`lv_color_t`).
    Struct { name: String, c_type: String },
    /// A plain-data struct LVGL copies, by reference.
    StructRef { name: String, c_type: String },
    /// An object pointer, as a view.
    Obj { name: String, nullable: bool },
    /// A string; `'static` when LVGL keeps the pointer.
    Str {
        name: String,
        is_static: bool,
        nullable: bool,
    },
    /// Filled by LVGL: returned instead of passed (`ty` is a Rust type).
    Out { name: String, ty: String },
    /// A style LVGL only reads, and may keep: `Style` or `ConstStyle`,
    /// always `'static`.
    Style { name: String, nullable: bool },
    /// A font, `&'static` (LVGL keeps it).
    Font { name: String, nullable: bool },
    /// A style selector (`lv_style_selector_t`): a part and states.
    Selector { name: String },
    /// Another object of an exclusive call: a `Handle`, resolved under the
    /// exclusive access (a view could not coexist with it).
    ObjHandle { name: String, nullable: bool },
    /// Data LVGL keeps, as an `lvgl-rust` type that guarantees its layout
    /// (`rust = "..."` in the overrides); `by_value` for `Copy` handles.
    Retained {
        name: String,
        ty: String,
        by_value: bool,
        nullable: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetPlan {
    Unit,
    Scalar(String),
    Enum(String),
    Struct(String),
    /// An object: `Option<&Obj>`, or a typed view when an override says so.
    View(Option<String>),
    /// A font, borrowed like a view.
    Font,
    /// An observer LVGL attached to the object (`lv_observer_t *`), removed
    /// with it: only success is reported, NULL being a failure.
    Observer,
    /// A string inside the object (`returns = "borrowed_internal"`): a
    /// shared setter could free it, so views copy it out (`x_into`) and only
    /// `ObjMut` borrows it.
    BorrowedStr,
}

/// Receivers whose resources the crate manages by hand.
const MANAGED: &[&str] = &[
    "lv_timer_t",
    "lv_display_t",
    "lv_indev_t",
    "lv_anim_t",
    "lv_group_t",
];

const PRIMITIVES: &[&str] = &[
    "i8",
    "i16",
    "i32",
    "i64",
    "u8",
    "u16",
    "u32",
    "u64",
    "isize",
    "usize",
    "f32",
    "f64",
    "bool",
    "c_char",
    "c_schar",
    "c_uchar",
    "c_short",
    "c_ushort",
    "c_int",
    "c_uint",
    "c_long",
    "c_ulong",
    "c_longlong",
    "c_ulonglong",
    "c_float",
    "c_double",
];

pub struct Classifier<'a> {
    pub bindings: &'a Bindings,
    pub headers: &'a Headers,
    pub tables: &'a Tables,
    /// Widget classes (`lv_<class>_class` statics), longest first.
    pub classes: Vec<String>,
}

impl<'a> Classifier<'a> {
    pub fn new(bindings: &'a Bindings, headers: &'a Headers, tables: &'a Tables) -> Self {
        let mut classes: Vec<String> = bindings
            .statics
            .iter()
            .filter_map(|s| s.strip_prefix("lv_")?.strip_suffix("_class"))
            .map(str::to_owned)
            .collect();
        classes.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        Classifier {
            bindings,
            headers,
            tables,
            classes,
        }
    }

    pub fn plans(&self) -> BTreeMap<String, Plan> {
        self.bindings
            .functions
            .values()
            .map(|f| (f.name.clone(), self.classify(f)))
            .collect()
    }

    pub fn classify(&self, f: &Function) -> Plan {
        let name = f.name.as_str();
        match self.tables.crate_owned(name) {
            Some(CrateOwnedKind::Skip) => return Plan::Skip("defined by the crate".into()),
            Some(CrateOwnedKind::Raw) => return Plan::Raw("crate-owned".into()),
            None => {}
        }
        if self.tables.classes.manual.iter().any(|m| m == name) {
            return Plan::Manual("wrapped by hand in the core".into());
        }
        let receiver = f.params.first().and_then(|p| p.ty.pointee_name());
        let managed =
            receiver.is_some_and(|r| MANAGED.contains(&r)) || name.starts_with("lv_event_dsc_");
        if managed {
            let why = if self.tables.classes.generate.iter().any(|g| g == name) {
                "generated with its owner type"
            } else {
                "crate-managed resource"
            };
            return Plan::Manual(why.into());
        }
        let header = self.headers.functions.get(name);
        if f.variadic || f.params.iter().any(|p| p.ty.named() == Some("va_list")) {
            return Plan::Skip("variadic".into());
        }
        if header.is_some_and(|h| h.deprecated) {
            return Plan::Skip("deprecated".into());
        }
        let Some(entry) = self.tables.access.functions.get(name) else {
            return Plan::Skip("no access.toml entry".into());
        };
        if entry.access == Access::Raw {
            return Plan::Raw(entry.why.clone().unwrap_or_else(|| "access.toml".into()));
        }
        if self.tables.relations.functions.contains_key(name) {
            // The object stays referenced after the call: wrapped once
            // relations clear it when that object is deleted.
            return Plan::Raw("stores another object (relations.toml)".into());
        }
        let overrides = self.tables.overrides.functions.get(name);
        let nullable = |param: &str| header.is_some_and(|h| h.nullable.iter().any(|n| n == param));

        let class = self.receiver_class(f);
        let style = class.is_none() && is_style_receiver(f);
        let skip_receiver = (class.is_some() || style) as usize;
        let create = class
            .as_deref()
            .is_some_and(|c| name == format!("lv_{c}_create"))
            && f.params.len() == 1
            && f.ret.pointee_name() == Some("lv_obj_t");

        let mut params = Vec::new();
        if !create {
            for p in &f.params[skip_receiver..] {
                let param_override = overrides.and_then(|o| o.params.get(&p.name));
                let kind = param_override.map(|o| o.kind);
                if let Some(rust) = param_override.and_then(|o| o.rust.as_ref()) {
                    let (by_value, writable) = RETAINED_TYPES
                        .iter()
                        .find(|(t, ..)| t == rust)
                        .map_or((false, false), |&(_, v, w)| (v, w));
                    match &p.ty {
                        CType::Ptr { mutable, .. } if !*mutable || writable => {
                            params.push(ParamPlan::Retained {
                                name: rust_ident(&p.name),
                                ty: rust.clone(),
                                by_value,
                                nullable: nullable(&p.name),
                            });
                            continue;
                        }
                        _ => {
                            return Plan::Raw(format!(
                                "parameter `{}`: retained data LVGL may write",
                                p.name
                            ));
                        }
                    }
                }
                match self.param(name, &p.name, &p.ty, kind, nullable(&p.name)) {
                    Ok(plan) => params.push(plan),
                    Err(why) => return Plan::Raw(format!("parameter `{}`: {why}", p.name)),
                }
            }
        }
        let ret = if create {
            RetPlan::Unit
        } else {
            let returns = overrides.and_then(|o| o.returns.as_ref());
            match self.ret(&f.ret, returns) {
                Ok(ret) => ret,
                Err(why) => return Plan::Raw(format!("return: {why}")),
            }
        };
        // The marker is trusted only when it names the class of the
        // widget (`Tables::validate` refuses a table where it does not).
        // `manual` functions never get here, and the creation is generated
        // (not raw, not consuming, not deprecated).
        let custom_base = create
            && !entry.consumes
            && class
                .as_deref()
                .is_some_and(|c| entry.plain_create.as_deref() == Some(&format!("lv_{c}_class")));
        let shape = match (entry.access, &class) {
            (Access::Shared, _) if create => Shape::Create {
                exclusive: false,
                custom_base,
            },
            // The parent's `ObjMut` lives on after the call: a creation
            // that may delete its receiver would leave it dangling.
            (Access::Exclusive, _) if create && entry.consumes => {
                return Plan::Raw("creation may delete its parent (consumes)".into());
            }
            (Access::Exclusive, _) if create => Shape::Create {
                exclusive: true,
                custom_base,
            },
            (Access::Pure | Access::Isr, _) if create => {
                return Plan::Raw("pure function creating an object".into());
            }
            // The style may be in use by objects: changes need exclusive
            // access whatever the function reaches.
            _ if style => Shape::Style,
            (Access::Shared, Some(_)) => Shape::View,
            (Access::Exclusive, Some(_)) => Shape::ObjMut {
                consumes: entry.consumes,
            },
            (Access::Shared, None) => Shape::LvglShared,
            (Access::Exclusive, None) => Shape::LvglExclusive,
            (Access::Pure | Access::Isr, None) => Shape::Free,
            (Access::Pure | Access::Isr, Some(_)) => {
                return Plan::Raw("pure function taking an object".into());
            }
            (Access::Raw, _) => unreachable!(),
        };
        if params
            .iter()
            .filter(|p| matches!(p, ParamPlan::Out { .. }))
            .count()
            > 1
        {
            return Plan::Raw("several out parameters (not generated yet)".into());
        }
        if shape == Shape::Free && matches!(ret, RetPlan::View(_)) {
            return Plan::Raw("returns an object without a token".into());
        }
        if ret == RetPlan::BorrowedStr && !matches!(shape, Shape::View | Shape::ObjMut { .. }) {
            return Plan::Raw("borrowed string without an object".into());
        }
        if ret == RetPlan::Font && !matches!(shape, Shape::View | Shape::LvglShared) {
            // The font is borrowed from shared access.
            return Plan::Raw("returns a font without shared access".into());
        }
        let exclusive = matches!(
            shape,
            Shape::ObjMut { .. } | Shape::LvglExclusive | Shape::Style
        );
        if exclusive {
            // A view of the other object cannot coexist with `&mut Lvgl`.
            for p in &mut params {
                if let ParamPlan::Obj { name, nullable } = p {
                    *p = ParamPlan::ObjHandle {
                        name: name.clone(),
                        nullable: *nullable,
                    };
                }
            }
        }
        if matches!(shape, Shape::ObjMut { consumes: true }) && matches!(ret, RetPlan::View(_)) {
            return Plan::Raw("consumes its receiver and returns an object".into());
        }
        let method_name = match &class {
            None if style => rust_ident(name.strip_prefix("lv_style_").unwrap_or(name)),
            Some(_) if create => "create".to_owned(),
            Some(c) => rust_ident(name.strip_prefix(&format!("lv_{c}_")).unwrap_or(name)),
            None => rust_ident(name.strip_prefix("lv_").unwrap_or(name)),
        };
        Plan::Method(Method {
            c_name: name.to_owned(),
            name: method_name,
            class,
            shape,
            params,
            ret,
            doc: header.map(|h| h.doc.clone()).unwrap_or_default(),
        })
    }

    /// The widget class of a function whose first parameter is an object
    /// and whose name starts with `lv_<class>_` (longest class first).
    fn receiver_class(&self, f: &Function) -> Option<String> {
        let first = f.params.first()?;
        let create_like = f.params.len() == 1 && f.name.ends_with("_create");
        if first.ty.pointee_name() != Some("lv_obj_t") {
            return None;
        }
        let class = self
            .classes
            .iter()
            .find(|c| f.name.starts_with(&format!("lv_{c}_")))?;
        if create_like && f.name != format!("lv_{class}_create") {
            return None;
        }
        Some(class.clone())
    }

    fn param(
        &self,
        function: &str,
        name: &str,
        ty: &CType,
        kind: Option<ParamKind>,
        nullable: bool,
    ) -> Result<ParamPlan, String> {
        let rust_name = rust_ident(name);
        match ty {
            CType::Named(n) if n == "lv_style_selector_t" => {
                Ok(ParamPlan::Selector { name: rust_name })
            }
            CType::Named(_) => {
                let plan = self.value(&rust_name, ty)?;
                // An index may reach an array access that LVGL checks only
                // with `LV_USE_CHECK_ARG`: wrapped once reviewed.
                if matches!(plan, ParamPlan::Scalar { .. })
                    && is_index(name)
                    && kind != Some(ParamKind::Checked)
                {
                    return Err(
                        "index parameter, not reviewed (overrides: kind = \"checked\")".into(),
                    );
                }
                Ok(plan)
            }
            CType::Ptr { mutable, pointee } => {
                let pointee_name = pointee.named().unwrap_or("");
                if pointee_name == "lv_obj_t" {
                    return Ok(ParamPlan::Obj {
                        name: rust_name,
                        nullable,
                    });
                }
                // Only `StyleMut` reaches a mutable style; LVGL only reads
                // the others, and safe code can only make `'static` ones.
                if pointee_name == "lv_style_t" && !mutable {
                    return Ok(ParamPlan::Style {
                        name: rust_name,
                        nullable,
                    });
                }
                // Fonts may sit in flash: LVGL must not write to them.
                if pointee_name == "lv_font_t" {
                    if *mutable {
                        return Err("writes into a font".into());
                    }
                    return Ok(ParamPlan::Font {
                        name: rust_name,
                        nullable,
                    });
                }
                if pointee_name == "c_char" && !mutable {
                    let is_static = match kind {
                        Some(ParamKind::CopiedStr) => false,
                        Some(ParamKind::StaticStr) => true,
                        None if function.ends_with("_static") => true,
                        _ => return Err("string kept by LVGL (retained)".into()),
                    };
                    return Ok(ParamPlan::Str {
                        name: rust_name,
                        is_static,
                        nullable,
                    });
                }
                match kind {
                    Some(ParamKind::Out) if *mutable => {
                        let ty = if self.is_plain_struct(pointee_name) {
                            format!("crate::sys::{pointee_name}")
                        } else {
                            match self.value("_", pointee)? {
                                ParamPlan::Scalar { ty, .. } => ty,
                                _ => return Err("out parameter of an unsupported type".into()),
                            }
                        };
                        Ok(ParamPlan::Out {
                            name: rust_name,
                            ty,
                        })
                    }
                    Some(ParamKind::Copied) if !mutable && self.is_plain_struct(pointee_name) => {
                        Ok(ParamPlan::StructRef {
                            name: rust_name,
                            c_type: pointee_name.to_owned(),
                        })
                    }
                    Some(kind) => Err(format!("{kind:?} parameters are not generated yet")),
                    None => Err("pointer kept by LVGL (retained)".into()),
                }
            }
            CType::Void | CType::Other(_) => Err("unsupported type".into()),
        }
    }

    fn value(&self, name: &str, ty: &CType) -> Result<ParamPlan, String> {
        let c_type = ty.named().unwrap_or_default();
        if PRIMITIVES.contains(&c_type) {
            return Ok(ParamPlan::Scalar {
                name: name.into(),
                ty: primitive_path(c_type),
            });
        }
        if self.is_enum(c_type) {
            return Ok(ParamPlan::Enum {
                name: name.into(),
                c_type: c_type.into(),
            });
        }
        if self.is_plain_struct(c_type) {
            return Ok(ParamPlan::Struct {
                name: name.into(),
                c_type: c_type.into(),
            });
        }
        match self.bindings.resolve(ty).named() {
            Some(resolved) if PRIMITIVES.contains(&resolved) => Ok(ParamPlan::Scalar {
                name: name.into(),
                ty: primitive_path(resolved),
            }),
            _ => Err(format!("unsupported type {c_type}")),
        }
    }

    fn ret(&self, ty: &CType, returns: Option<&Returns>) -> Result<RetPlan, String> {
        match ty {
            CType::Void => Ok(RetPlan::Unit),
            CType::Named(_) => Ok(match self.value("_", ty)? {
                ParamPlan::Scalar { ty, .. } => RetPlan::Scalar(ty),
                ParamPlan::Enum { c_type, .. } => RetPlan::Enum(c_type),
                ParamPlan::Struct { c_type, .. } => RetPlan::Struct(c_type),
                _ => unreachable!(),
            }),
            CType::Ptr {
                mutable: false,
                pointee,
            } if pointee.named() == Some("lv_font_t") => Ok(RetPlan::Font),
            CType::Ptr { pointee, .. } if pointee.named() == Some("lv_observer_t") => {
                Ok(RetPlan::Observer)
            }
            CType::Ptr { pointee, .. } if pointee.named() == Some("lv_obj_t") => match returns {
                Some(Returns::View { view }) => {
                    if self.classes.iter().any(|c| c == view) {
                        Ok(RetPlan::View(Some(view.clone())))
                    } else {
                        Err(format!(
                            "returns view `{view}`, which is not a widget class"
                        ))
                    }
                }
                Some(Returns::Keyword(ReturnKeyword::BorrowedInternal)) => {
                    Err("object returns cannot be borrowed_internal".into())
                }
                None => Ok(RetPlan::View(None)),
            },
            CType::Ptr { pointee, .. } => match returns {
                Some(Returns::Keyword(ReturnKeyword::BorrowedInternal))
                    if pointee.named() == Some("c_char") =>
                {
                    Ok(RetPlan::BorrowedStr)
                }
                Some(Returns::Keyword(ReturnKeyword::BorrowedInternal)) => {
                    Err("borrowed_internal returns other than strings are not generated yet".into())
                }
                _ => Err("pointer return".into()),
            },
            CType::Other(_) => Err("unsupported return type".into()),
        }
    }

    /// An integer alias with `<alias>_<VARIANT>` constants.
    pub fn is_enum(&self, c_type: &str) -> bool {
        let integer = matches!(
            self.bindings.resolve(&CType::Named(c_type.into())).named(),
            Some("c_uint" | "c_int" | "u8" | "u16" | "u32" | "i8" | "i16" | "i32")
        );
        integer && self.bindings.aliases.contains_key(c_type) && !self.variants(c_type).is_empty()
    }

    /// `(const name, rust variant name)` for an enum type.
    pub fn variants(&self, c_type: &str) -> Vec<(String, String)> {
        let prefix = format!("{c_type}_");
        let names: Vec<&str> = self
            .bindings
            .consts
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .collect();
        let common = common_prefix(&names);
        names
            .iter()
            .map(|n| {
                let short = &n[common.len()..];
                let short = if short.is_empty() { n } else { short };
                let short = if short.starts_with(|c: char| c.is_ascii_digit()) {
                    format!("_{short}")
                } else {
                    short.to_owned()
                };
                (format!("{prefix}{n}"), short)
            })
            .collect()
    }

    fn is_plain_struct(&self, c_type: &str) -> bool {
        let target = match self.bindings.aliases.get(c_type) {
            Some(CType::Named(target)) => target.as_str(),
            _ => c_type,
        };
        self.bindings.structs.get(target).copied().unwrap_or(false)
    }
}

/// `lv_style_<x>(lv_style_t * style, ...)`.
fn is_style_receiver(f: &Function) -> bool {
    f.name.starts_with("lv_style_")
        && f.params.first().is_some_and(|p| {
            matches!(&p.ty, CType::Ptr { mutable: true, pointee } if pointee.named() == Some("lv_style_t"))
        })
}

/// Parameter names that index an array or select an item.
fn is_index(name: &str) -> bool {
    name.contains("idx")
        || name.contains("index")
        || name == "id"
        || name.ends_with("_id")
        || name == "row"
        || name == "col"
        || name == "sel_opt"
        || name.starts_with("sel_")
        || name == "i"
        || name == "n"
}

/// The longest prefix shared by every name that ends with `_`.
fn common_prefix(names: &[&str]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut len = first.len();
    for name in &names[1..] {
        len = len.min(
            first
                .bytes()
                .zip(name.bytes())
                .take_while(|(a, b)| a == b)
                .count(),
        );
    }
    match first[..len].rfind('_') {
        Some(end) if names.len() > 1 => first[..=end].to_owned(),
        _ => match first.rfind('_') {
            // A single variant keeps its last word.
            Some(end) if names.len() == 1 => first[..=end].to_owned(),
            _ => String::new(),
        },
    }
}

fn primitive_path(ty: &str) -> String {
    if ty.starts_with("c_") {
        format!("core::ffi::{ty}")
    } else {
        ty.to_owned()
    }
}

/// Escapes Rust keywords with a trailing underscore.
pub fn rust_ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
        "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
        "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
        "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do",
        "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
        "gen",
    ];
    if KEYWORDS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_owned()
    }
}

/// `lv_label_long_mode_t` -> `LabelLongMode`.
pub fn type_name(c_type: &str) -> String {
    let base = c_type.strip_prefix("lv_").unwrap_or(c_type);
    let base = base.strip_suffix("_t").unwrap_or(base);
    camel(base)
}

pub fn camel(snake: &str) -> String {
    snake
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars
                .next()
                .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(type_name("lv_label_long_mode_t"), "LabelLongMode");
        assert_eq!(type_name("lv_align_t"), "Align");
        assert_eq!(rust_ident("move"), "move_");
        assert_eq!(
            common_prefix(&["LV_ALIGN_CENTER", "LV_ALIGN_TOP_LEFT"]),
            "LV_ALIGN_"
        );
        assert_eq!(common_prefix(&["LV_OPA_0", "LV_OPA_10"]), "LV_OPA_");
        assert_eq!(common_prefix(&["LV_DIR_NONE"]), "LV_DIR_");
    }
}

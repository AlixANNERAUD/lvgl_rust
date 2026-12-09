//! The call graph and the classification it gives every function.
//!
//! Edges:
//! - `Call`: a direct call;
//! - `Indirect`: an indirect call reaches the functions stored in its slot
//!   (struct field) anywhere in LVGL, or passed by callers for a called
//!   parameter; when the target is not a slot or a parameter, every
//!   address-taken function of the same signature (except event handlers);
//! - `Send`: an event send with a constant code reaches the handlers
//!   registered for that code (or for every code); any other send reaches
//!   every handler;
//! - `Schedule`: passing a function as an argument (other than an event
//!   handler registration) or storing its address: it may run later, from
//!   `lv_timer_handler`.
//!
//! A function that reaches a sink through `Call`, `Indirect` and `Send`
//! edges is exclusive; one that needs a `Schedule` edge to reach a deleting
//! sink is raw (it schedules a deletion that runs without the crate's
//! checks); anything else is shared.

use super::identity::{AnimationConfig, AnimationKey, Animations};
use super::ir::{Arg, Ev, Function, Held, Module, SiteKind, Stored, Target, Val};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// `audit.toml`: how the audit reads LVGL.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditConfig {
    /// Functions that free objects or memory objects point to, or reorder
    /// or shrink children arrays (`unit::name` for static functions).
    pub sinks: Vec<String>,
    /// The sinks that delete objects: an exclusive call that can reach one
    /// may delete its own receiver, so its `ObjMut` method consumes it.
    #[serde(default)]
    pub deleting_sinks: Vec<String>,
    /// Struct type of globals emitted with a literal type, by name pattern.
    #[serde(default)]
    pub literal_globals: BTreeMap<String, String>,
    /// Fields whose callback runs for the instance the caller just filled
    /// (`lv_anim_start` calls the animation's own `exec_cb`): a callback
    /// stored in them is attributed to the function that stores it, as a
    /// call (`"immediate"`) or as scheduled work (`"later"`), not to every
    /// indirect call through the field.
    #[serde(default)]
    pub caller_slots: BTreeMap<String, CallerSlot>,
    /// Animation functions and fields, to tell animations apart
    /// (`identity.rs`).
    #[serde(default)]
    pub animation: Option<AnimationConfig>,
    /// Calls that cannot happen in a calling context, with the reason.
    #[serde(default)]
    pub infeasible: BTreeMap<String, Infeasible>,
    /// Object creation, specialised by the class being built.
    #[serde(default)]
    pub construction: Option<Construction>,
    /// Event senders: the index of the event code argument.
    #[serde(default)]
    pub send: BTreeMap<String, usize>,
    /// Event handler registrations: `[callback index, code index]`.
    #[serde(default)]
    pub register_event: BTreeMap<String, [usize; 2]>,
    /// Functions whose indirect calls run event handlers; the handlers are
    /// connected at the send sites instead.
    #[serde(default)]
    pub event_dispatch: Vec<String>,
    /// Widgets lvgl-rust does not wrap (deprecated): their handlers exist
    /// only on objects created through `sys`, whose code carries the
    /// obligation, and are left out of event sends.
    #[serde(default)]
    pub unwrapped_widgets: Vec<String>,
    /// Widgets that send events to objects of other widgets they neither
    /// create nor are created by (the keyboard to its textarea).
    #[serde(default)]
    pub peers: BTreeMap<String, Vec<String>>,
    /// Hand decisions that override the graph, with a reason.
    #[serde(default)]
    pub exceptions: BTreeMap<String, Exception>,
    /// Functions to omit from the table.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// The function safe code sends object events with (`lv_obj_send_event`).
    #[serde(default)]
    pub object_sender: Option<String>,
    /// The function LVGL sends display events with
    /// (`lv_display_send_event`): its call sites with a constant code tell
    /// which codes reach display handlers.
    #[serde(default)]
    pub display_sender: Option<String>,
    /// Functions that return or dereference the event parameter: a handler
    /// that calls one under a code reads that code's parameter.
    #[serde(default)]
    pub param_getters: Vec<String>,
    /// Getters that check the parameter for NULL before reading it: calls
    /// to them are not reads (and are not followed).
    #[serde(default)]
    pub param_checked_getters: Vec<String>,
    /// Event codes whose handlers run where only queries make sense (draw
    /// and query codes): a hold across them restricts their handlers
    /// instead of making the freeing function exclusive.
    #[serde(default)]
    pub blockable_codes: Vec<String>,
    /// Hand decisions on event codes, with a reason.
    #[serde(default)]
    pub event_policy: BTreeMap<String, EventPolicy>,
    /// The functions that release memory, with the index of the pointer
    /// argument they free (`lv_free = 0`, `lv_realloc = 0`).
    #[serde(default)]
    pub free_primitives: BTreeMap<String, usize>,
    /// Functions that return fresh memory (`lv_malloc`): freeing what they
    /// returned, before it is published, cannot invalidate a hold.
    #[serde(default)]
    pub alloc_primitives: Vec<String>,
    /// Functions that free memory they allocated only on paths where it
    /// was not published (the analysis does not follow paths), with the
    /// reason.
    #[serde(default)]
    pub unpublished: BTreeMap<String, String>,
    /// Holds that a runtime check of the crate makes harmless.
    #[serde(default)]
    pub guarded: BTreeMap<String, Guarded>,
    /// Deleting calls that delete only an object the function created
    /// itself, never its receiver: they do not make it consume its
    /// receiver (the function stays exclusive).
    #[serde(default)]
    pub own_deletions: BTreeMap<String, OwnDeletion>,
}

/// `[own_deletions.<function>]`: the direct `calls` of the function delete
/// only an object it created itself (a child of its receiver, never the
/// receiver or an ancestor), with the reason. `consumes` is computed
/// without these edges; any other path to a deleting sink still counts.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnDeletion {
    pub calls: Vec<String>,
    pub why: String,
}

/// A hold made harmless by a runtime check (`[guarded.<name>]`): hazards
/// on these regions through these freers are not counted.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guarded {
    /// Regions as the analysis prints them (`Copy(_lv_event_list_t.0/*)`),
    /// `*` matching anything.
    pub regions: Vec<String>,
    /// The freeing functions the check covers (empty: any).
    #[serde(default)]
    pub freers: Vec<String>,
    /// The frames whose holds the check covers (empty: any).
    #[serde(default)]
    pub holders: Vec<String>,
    /// Functions through which the free must happen (its witness chain
    /// names one of them; empty: any).
    #[serde(default)]
    pub via: Vec<String>,
    /// The check, where it lives.
    pub check: String,
    pub why: String,
}

/// A hand decision on an event code (`[event_policy.LV_EVENT_X]`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventPolicy {
    /// `"shared"`, `"restricted"` or `"none"`.
    #[serde(default)]
    pub handler: Option<String>,
    /// `"no"` to forbid sending the code from safe code.
    #[serde(default)]
    pub sendable: Option<String>,
    pub why: String,
}

/// `[infeasible.<name>]`: inside calls from `context` (`"caller ->
/// callee"`), the callee never makes the listed calls (a condition on its
/// arguments that the caller always meets). The callee is specialised for
/// that caller without them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Infeasible {
    pub context: String,
    pub calls: Vec<String>,
    pub why: String,
}

/// `[construction]`: `init(obj)` right after `obj = create(class, ...)`
/// builds an object of that class, so `construct` runs only the
/// constructors of the class and its bases. Such an `init` call goes to a
/// copy of `init` and `construct` specialised for the class, whose
/// indirect call through the constructor field reaches only those
/// constructors.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Construction {
    /// Allocates an object of the class at argument 0 and returns it.
    pub create: String,
    /// Initialises the object at argument 0; calls `construct`.
    pub init: String,
    /// Runs the constructors (calls itself for the base class first).
    pub construct: String,
    /// The class struct and, in its initializer, the base class and
    /// constructor fields.
    pub class_structure: String,
    pub base_field: usize,
    pub constructor_field: usize,
    pub why: String,
}

/// The class the object `init` receives at call site `site` of `f` has
/// when `site` passes a local whose only value is the result of a
/// `create(@class, ...)` call, and every path between them runs no other
/// call and no store through a pointer (nothing can change the class).
fn constructed_class(f: &Function, c: &Construction, site: usize) -> Option<String> {
    let held = &f.held;
    let Some(Val::Var(local)) = held.sites[site].args.first() else {
        return None;
    };
    let alloca = held.allocas.get(local)?;
    let [Val::Ret(create_site)] = alloca.stores.as_slice() else {
        return None;
    };
    if alloca.escaped {
        return None;
    }
    let create = &held.sites[*create_site];
    let SiteKind::Call(m) = create.kind else {
        return None;
    };
    if f.calls[m].callee != c.create {
        return None;
    }
    let Some(Val::Global(class)) = create.args.first() else {
        return None;
    };
    // Every path from the creation to `init` runs only instructions laid
    // out between them, with no other call and no store through a pointer.
    let block_of = |site: usize| held.events.iter().position(|b| b.contains(&Ev::Call(site)));
    let (first, last) = (block_of(*create_site)?, block_of(site)?);
    if last < first {
        return None;
    }
    for b in first + 1..=last {
        let entered_in_range = held
            .succ
            .iter()
            .enumerate()
            .filter(|(_, succ)| succ.contains(&b))
            .all(|(p, _)| first <= p && p < b);
        if !entered_in_range {
            return None;
        }
    }
    for (b, events) in held.events.iter().enumerate().take(last + 1).skip(first) {
        let from = if b == first {
            events.iter().position(|e| *e == Ev::Call(*create_site))? + 1
        } else {
            0
        };
        let to = if b == last {
            events.iter().position(|e| *e == Ev::Call(site))?
        } else {
            events.len()
        };
        if from > to || events[from..to].iter().any(|e| matches!(e, Ev::Call(_))) {
            return None;
        }
    }
    let (from, to) = (create.order, held.sites[site].order);
    if from >= to || held.stores.iter().any(|(_, _, o)| (from..to).contains(o)) {
        return None;
    }
    Some(class.clone())
}

/// The blocks that run from the entry to the end of the function, when
/// every block on the way has at most one successor (`None`: a branch, a
/// loop, or a block that is not reachable).
fn straight_path(held: &Held) -> Option<Vec<usize>> {
    let mut path = vec![0];
    loop {
        let block = *path.last()?;
        match held.succ.get(block)?.as_slice() {
            [] => return Some(path),
            [next] if !path.contains(next) => path.push(*next),
            _ => return None,
        }
    }
}

/// The class `f` builds when `f` is a plain creation function: it takes
/// the parent as its only parameter and does nothing but
/// `obj = create(@class, parent); init(obj); return obj;`. The audit
/// records the class as `plain_create` in `access.toml`: the creation of
/// such a widget is the same as `CustomClass::create` makes for a class of
/// the application, so the widget can implement `CustomBase`.
///
/// All of the following must hold, otherwise the function does more than
/// create (an extra call, a store, a check that returns early):
/// - the signature is `ptr(ptr)`;
/// - its calls are exactly `create` then `init`, with no indirect call, no
///   store through a pointer, no store of a function address and no
///   function address that escapes;
/// - it has no instruction that the model does not follow
///   (`Function::unmodelled`: inline assembly, atomic operations, fences,
///   `llvm.*` intrinsics with effects);
/// - no block has two successors (`-O0` keeps the empty blocks of the log
///   macros, so one block is not required), and the blocks that run from
///   the entry to the `ret` hold `create` and then `init`;
/// - `create` receives the class and the local that holds the parameter,
///   which nothing else writes and whose address does not escape;
/// - `constructed_class` proves that `init` receives the object `create`
///   returned;
/// - the function returns only that object.
pub fn plain_creation(f: &Function, c: &Construction) -> Option<String> {
    if f.signature != "ptr(ptr)"
        || !f.indirect.is_empty()
        || !f.stores.is_empty()
        || !f.unmodelled.is_empty()
    {
        return None;
    }
    let [create_call, init_call] = f.calls.as_slice() else {
        return None;
    };
    if create_call.callee != c.create || init_call.callee != c.init {
        return None;
    }
    let held = &f.held;
    if !f.refs.is_empty()
        || !held.stores.is_empty()
        || !held.scalar_stores.is_empty()
        || held.succ.iter().any(|succ| succ.len() > 1)
    {
        return None;
    }
    let create_site = held
        .sites
        .iter()
        .position(|s| s.kind == SiteKind::Call(0))?;
    let init_site = held
        .sites
        .iter()
        .position(|s| s.kind == SiteKind::Call(1))?;
    // The only path runs create, then init, then returns.
    let path = straight_path(held)?;
    if !path.last().is_some_and(|b| held.return_blocks.contains(b)) {
        return None;
    }
    let place = |site: usize| {
        let block = held
            .events
            .iter()
            .position(|b| b.contains(&Ev::Call(site)))?;
        let index = held.events[block]
            .iter()
            .position(|e| *e == Ev::Call(site))?;
        Some((path.iter().position(|b| *b == block)?, index))
    };
    if place(create_site)? >= place(init_site)? {
        return None;
    }
    let [Val::Global(class), Val::Var(parent)] = held.sites[create_site].args.as_slice() else {
        return None;
    };
    let parent = held.allocas.get(parent)?;
    if parent.stores.as_slice() != [Val::Param(0)] || parent.escaped {
        return None;
    }
    let object = held.sites[init_site].args.first()?;
    if held.returns.is_empty() || held.returns.iter().any(|r| r != object) {
        return None;
    }
    if constructed_class(f, c, init_site).as_deref() != Some(class.as_str()) {
        return None;
    }
    Some(class.clone())
}

/// The constructors of `class` and its bases (`None`: a class without a
/// known initializer).
fn class_constructors(module: &Module, c: &Construction, class: &str) -> Option<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    let mut current = class.to_owned();
    for _ in 0..64 {
        let fields = module.global_inits.get(&current)?;
        for g in fields.get(c.constructor_field).into_iter().flatten() {
            if module.functions.contains_key(g) {
                out.insert(g.clone());
            }
        }
        match fields.get(c.base_field).and_then(|b| b.first()) {
            Some(base) => current = base.clone(),
            None => return Some(out),
        }
    }
    None // a cycle
}

/// Specialises construction per class (`[construction]`).
fn specialise_construction(
    module: &Module,
    c: &Construction,
    edges: &mut BTreeMap<String, Vec<Out>>,
    site_outs: &mut BTreeMap<String, SiteOuts>,
) -> Result<(), String> {
    for name in [&c.create, &c.init, &c.construct] {
        if !module.functions.contains_key(name) {
            return Err(format!(
                "audit.toml: [construction] names {name}, which is not defined"
            ));
        }
    }
    let slot = format!("{}.{}", c.class_structure, c.constructor_field);
    let construct = &module.functions[&c.construct];
    if construct.indirect.len() != 1 || construct.indirect[0].target != Target::Slot(slot.clone()) {
        return Err(format!(
            "audit.toml: [construction] {} must make one indirect call, through {slot}",
            c.construct
        ));
    }
    let all: BTreeSet<&str> = module
        .global_slots
        .iter()
        .filter(|(s, _)| *s == slot)
        .map(|(_, g)| g.as_str())
        .collect();
    let mut made: BTreeSet<String> = BTreeSet::new();
    for (name, f) in &module.functions {
        for (site, s) in f.held.sites.iter().enumerate() {
            let SiteKind::Call(m) = s.kind else { continue };
            if f.calls[m].callee != c.init {
                continue;
            }
            let Some(class) = constructed_class(f, c, site) else {
                continue;
            };
            let Some(allowed) = class_constructors(module, c, &class) else {
                continue;
            };
            let init_node = format!("{}#class({class})", c.init);
            let construct_node = format!("{}#class({class})", c.construct);
            if made.insert(class.clone()) {
                specialise(edges, site_outs, &c.init, &init_node, |o| {
                    let mut o = o.clone();
                    if o.to == c.construct && o.kind == Edge::Call {
                        o.to = construct_node.clone();
                    }
                    Some(o)
                });
                specialise(edges, site_outs, &c.construct, &construct_node, |o| {
                    if o.kind == Edge::Indirect
                        && all.contains(o.to.as_str())
                        && !allowed.contains(&o.to)
                    {
                        return None;
                    }
                    let mut o = o.clone();
                    if o.to == c.construct && o.kind == Edge::Call {
                        o.to = construct_node.clone();
                    }
                    Some(o)
                });
            }
            if let Some(outs) = site_outs
                .get_mut(name)
                .and_then(|(calls, _)| calls.get_mut(m))
            {
                for o in outs.iter_mut() {
                    if o.to == c.init {
                        o.to = init_node.clone();
                    }
                }
            }
        }
    }
    // Plain edges follow the per-site ones.
    for (name, f) in &module.functions {
        if !f.calls.iter().any(|call| call.callee == c.init) {
            continue;
        }
        let Some((calls, _)) = site_outs.get(name) else {
            continue;
        };
        let to_init: Vec<Out> = f
            .calls
            .iter()
            .enumerate()
            .filter(|(_, call)| call.callee == c.init)
            .flat_map(|(m, _)| calls.get(m).into_iter().flatten().cloned())
            .collect();
        if let Some(plain) = edges.get_mut(name) {
            plain.retain(|o| o.to != c.init);
            plain.extend(to_init);
        }
    }
    Ok(())
}

/// Splits `"caller -> callee"`.
fn call_pair(text: &str) -> Result<(&str, &str), String> {
    text.split_once(" -> ")
        .map(|(a, b)| (a.trim(), b.trim()))
        .ok_or_else(|| format!("audit.toml: expected \"caller -> callee\", got {text:?}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallerSlot {
    Immediate,
    Later,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exception {
    pub access: String,
    pub why: String,
    #[serde(default)]
    pub consumes: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edge {
    Call,
    Indirect,
    Send,
    Schedule,
}

/// An edge, with what it does to the event code being dispatched.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Out {
    pub(crate) to: String,
    pub(crate) kind: Edge,
    /// Taken only for these codes (`None`: any).
    pub(crate) guard: Option<Vec<i64>>,
    /// Starts dispatching this code.
    pub(crate) sets: Option<i64>,
    /// Forwards the event being dispatched (its code stays known).
    pub(crate) carry: bool,
    /// An indirect call through the animation `deleted_cb` field.
    pub(crate) deleted_slot: bool,
}

impl Out {
    fn new(to: impl Into<String>, kind: Edge) -> Self {
        Out {
            to: to.into(),
            kind,
            guard: None,
            sets: None,
            carry: false,
            deleted_slot: false,
        }
    }
}

/// `dropdown` for `widgets/dropdown/lv_dropdown`; `None` for core code.
fn widget_of(unit: &str) -> Option<&str> {
    unit.strip_prefix("widgets/")?.split('/').next()
}

/// The edges of each call site of a function: `(calls, indirect)`.
pub(crate) type SiteOuts = (Vec<Vec<Out>>, Vec<Vec<Out>>);

pub struct Graph {
    pub(crate) edges: BTreeMap<String, Vec<Out>>,
    /// The edges of each call site: `(calls, indirect)` of every function,
    /// indexed like `Function::calls` and `Function::indirect`.
    pub(crate) site_outs: BTreeMap<String, SiteOuts>,
    /// Functions stored in each of `caller_slots` (their indirect calls
    /// have no edges: the installers call them).
    pub(crate) caller_slot_funcs: BTreeMap<String, BTreeSet<String>>,
    slots: BTreeMap<String, BTreeSet<String>>,
    sinks: BTreeSet<String>,
    deleting: BTreeSet<String>,
    /// Event handlers and the codes they are registered for (`None`: any).
    pub handlers: BTreeMap<String, BTreeSet<Option<i64>>>,
    /// Animation profiles and where callbacks land (`identity.rs`).
    pub animations: Animations,
    /// Nodes specialised for an animation key.
    pub animation_nodes: BTreeMap<String, AnimationKey>,
}

/// Every edge of `from`, in `edges` and in its per-site lists.
fn outs_mut<'a>(
    edges: &'a mut BTreeMap<String, Vec<Out>>,
    site_outs: &'a mut BTreeMap<String, SiteOuts>,
    from: &str,
) -> impl Iterator<Item = &'a mut Out> {
    let plain = edges.get_mut(from).into_iter().flatten();
    let sites = site_outs
        .get_mut(from)
        .into_iter()
        .flat_map(|(c, i)| c.iter_mut().chain(i.iter_mut()))
        .flatten();
    plain.chain(sites)
}

/// Adds node `special`: a copy of `base` whose edges `map` rewrites or
/// drops.
fn specialise(
    edges: &mut BTreeMap<String, Vec<Out>>,
    site_outs: &mut BTreeMap<String, SiteOuts>,
    base: &str,
    special: &str,
    map: impl Fn(&Out) -> Option<Out>,
) {
    let plain: Vec<Out> = edges
        .get(base)
        .into_iter()
        .flatten()
        .filter_map(&map)
        .collect();
    edges.insert(special.to_owned(), plain);
    if let Some((c, i)) = site_outs.get(base) {
        let rewrite = |sites: &Vec<Vec<Out>>| -> Vec<Vec<Out>> {
            sites
                .iter()
                .map(|s| s.iter().filter_map(&map).collect())
                .collect()
        };
        let special_sites = (rewrite(c), rewrite(i));
        site_outs.insert(special.to_owned(), special_sites);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Shared,
    /// Reaches a sink: the witness path.
    Exclusive(Vec<String>),
    /// Schedules a deletion: the witness path.
    Raw(Vec<String>),
}

type ParamKey = (String, usize);

impl Graph {
    pub fn build(module: &Module, config: &AuditConfig) -> Result<Graph, String> {
        // Event handlers, by registered code, and the widgets that register
        // them (`None`: core code, on arbitrary objects).
        let mut handlers: BTreeMap<String, BTreeSet<Option<i64>>> = BTreeMap::new();
        let mut registered_by: BTreeMap<String, BTreeSet<Option<String>>> = BTreeMap::new();
        for f in module.functions.values() {
            for call in &f.calls {
                if let Some(&[cb, code]) = config.register_event.get(&call.callee) {
                    if let Some(Arg::Function(handler)) = call.args.get(cb) {
                        let code = match call.args.get(code) {
                            Some(Arg::Int(c)) if *c != 0 => Some(*c),
                            Some(Arg::Ints(_)) => None,
                            // A trigger chosen by the registrar's caller:
                            // the handler runs only if that registrar is
                            // used, which then schedules it (below).
                            Some(Arg::Param(_)) => continue,
                            _ => None, // LV_EVENT_ALL or computed
                        };
                        if widget_of(&f.unit)
                            .is_some_and(|w| config.unwrapped_widgets.iter().any(|u| u == w))
                        {
                            continue;
                        }
                        handlers.entry(handler.clone()).or_default().insert(code);
                        registered_by
                            .entry(handler.clone())
                            .or_default()
                            .insert(widget_of(&f.unit).map(str::to_owned));
                    }
                }
            }
        }

        // Slots and parameter summaries.
        let mut slot_funcs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (slot, g) in &module.global_slots {
            slot_funcs
                .entry(slot.clone())
                .or_default()
                .insert(g.clone());
        }
        let mut param_slots: BTreeMap<ParamKey, Vec<String>> = BTreeMap::new();
        let mut param_called: BTreeSet<ParamKey> = BTreeSet::new();
        let mut passthrough: BTreeMap<ParamKey, Vec<ParamKey>> = BTreeMap::new();
        for (name, f) in &module.functions {
            for (slot, stored) in &f.stores {
                match stored {
                    Stored::Function(g) => {
                        slot_funcs
                            .entry(slot.clone())
                            .or_default()
                            .insert(g.clone());
                    }
                    Stored::Param(k) => param_slots
                        .entry((name.clone(), *k))
                        .or_default()
                        .push(slot.clone()),
                }
            }
            for indirect in &f.indirect {
                if let Target::Param(k) = indirect.target {
                    param_called.insert((name.clone(), k));
                }
            }
            for call in &f.calls {
                for (i, arg) in call.args.iter().enumerate() {
                    if let Arg::Param(k) = arg {
                        passthrough
                            .entry((name.clone(), *k))
                            .or_default()
                            .push((call.callee.clone(), i));
                    }
                }
            }
        }
        // Functions passed as arguments flow into the callee's slots, or are
        // called by it (an indirect edge from the caller).
        // A function whose address only ever lands in known slots can only
        // be called through those slots; the others escape, and unresolved
        // indirect calls may reach them.
        let mut escaped: BTreeSet<String> = BTreeSet::new();
        let mut caller_slot_funcs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for f in module.functions.values() {
            for (slot, stored) in &f.stores {
                if let Stored::Function(g) = stored {
                    if config.caller_slots.contains_key(slot) {
                        caller_slot_funcs
                            .entry(slot.clone())
                            .or_default()
                            .insert(g.clone());
                    }
                }
            }
        }
        let mut flow_edges: Vec<(String, String)> = Vec::new();
        let caller_slot = |slot: &str| config.caller_slots.get(slot).copied();
        let mut caller_edges: Vec<(String, String, Edge)> = Vec::new();
        for (name, f) in &module.functions {
            escaped.extend(f.refs.iter().cloned());
            for call in &f.calls {
                for (i, arg) in call.args.iter().enumerate() {
                    if let Arg::Function(g) = arg {
                        let mut seen = BTreeSet::new();
                        let mut stack = vec![(call.callee.clone(), i)];
                        while let Some(key) = stack.pop() {
                            if !seen.insert(key.clone()) {
                                continue;
                            }
                            if !module.functions.contains_key(&key.0) {
                                escaped.insert(g.clone()); // an unknown callee keeps it
                            }
                            for slot in param_slots.get(&key).into_iter().flatten() {
                                if caller_slot(slot).is_some() {
                                    caller_slot_funcs
                                        .entry(slot.clone())
                                        .or_default()
                                        .insert(g.clone());
                                }
                                match caller_slot(slot) {
                                    Some(CallerSlot::Immediate) => {
                                        caller_edges.push((name.clone(), g.clone(), Edge::Indirect))
                                    }
                                    Some(CallerSlot::Later) => {
                                        caller_edges.push((name.clone(), g.clone(), Edge::Schedule))
                                    }
                                    None => {
                                        slot_funcs
                                            .entry(slot.clone())
                                            .or_default()
                                            .insert(g.clone());
                                    }
                                }
                            }
                            if param_called.contains(&key) {
                                flow_edges.push((name.clone(), g.clone()));
                            }
                            stack.extend(passthrough.get(&key).into_iter().flatten().cloned());
                        }
                    }
                }
            }
        }
        escaped.extend(module.global_refs.iter().cloned());
        let taken = escaped;
        let animations = Animations::new(
            module,
            config.animation.as_ref(),
            &param_slots,
            &passthrough,
        )?;
        // Removals specialised by the animations they can reach.
        let mut animation_requests: BTreeSet<(String, AnimationKey)> = BTreeSet::new();
        let mut by_signature: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for name in &taken {
            if handlers.contains_key(name) {
                continue;
            }
            if let Some(f) = module.functions.get(name) {
                by_signature.entry(&f.signature).or_default().push(name);
            }
        }

        // Event parameters: passed to `lv_event_get_code`, forwarded to
        // another function's event parameter, or the event of a handler
        // (parameter 0) or class callback (parameter 1).
        let mut event_params: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
        for (name, f) in &module.functions {
            event_params
                .entry(name.clone())
                .or_default()
                .extend(f.event_params.iter().copied());
        }
        for h in handlers.keys() {
            event_params.entry(h.clone()).or_default().insert(0);
        }
        for (slot, funcs) in &slot_funcs {
            if slot == "_lv_obj_class_t.3" {
                for f in funcs {
                    event_params.entry(f.clone()).or_default().insert(1);
                }
            }
        }
        let forwards = |caller: &str,
                        args: &[Arg],
                        callee: &str,
                        params: &BTreeMap<String, BTreeSet<usize>>|
         -> bool {
            let (Some(mine), Some(theirs)) = (params.get(caller), params.get(callee)) else {
                return false;
            };
            args.iter()
                .enumerate()
                .any(|(j, a)| matches!(a, Arg::Param(k) if mine.contains(k)) && theirs.contains(&j))
        };
        // Propagate backwards: a parameter forwarded to an event parameter
        // is one too.
        for _ in 0..8 {
            let mut added = Vec::new();
            for (name, f) in &module.functions {
                let direct = f.calls.iter().map(|c| (vec![c.callee.clone()], &c.args));
                let indirect = f.indirect.iter().filter_map(|i| match &i.target {
                    Target::Slot(slot) => Some((
                        slot_funcs
                            .get(slot)
                            .into_iter()
                            .flatten()
                            .cloned()
                            .collect(),
                        &i.args,
                    )),
                    _ => None,
                });
                for (callees, args) in direct.chain(indirect) {
                    for callee in callees {
                        let Some(theirs) = event_params.get(&callee) else {
                            continue;
                        };
                        for (j, a) in args.iter().enumerate() {
                            if let Arg::Param(k) = a {
                                if theirs.contains(&j) && !event_params[name].contains(k) {
                                    added.push((name.clone(), *k));
                                }
                            }
                        }
                    }
                }
            }
            if added.is_empty() {
                break;
            }
            for (name, k) in added {
                event_params.entry(name).or_default().insert(k);
            }
        }
        // The event machinery: senders build the event from their code, and
        // dispatchers forward it.
        let machinery = |name: &str| {
            config.send.contains_key(name) || config.event_dispatch.iter().any(|d| d == name)
        };

        // Which widgets' objects a widget's code can send to: its own, those
        // of widgets it creates, those of widgets that create it (it may be
        // their part), and its listed peers.
        let widgets: BTreeSet<&str> = module
            .functions
            .values()
            .filter_map(|f| widget_of(&f.unit))
            .collect();
        let mut creates: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for f in module.functions.values() {
            if let Some(w) = widget_of(&f.unit) {
                for call in &f.calls {
                    let created = call
                        .callee
                        .strip_prefix("lv_")
                        .and_then(|c| c.strip_suffix("_create"));
                    if let Some(created) = created.filter(|c| widgets.contains(c)) {
                        creates.entry(w).or_default().insert(created);
                    }
                }
            }
        }
        let reaches = |sender: Option<&str>, registrar: Option<&str>| -> bool {
            match (sender, registrar) {
                (None, _) | (_, None) => true,
                (Some(s), Some(r)) => {
                    s == r
                        || creates.get(r).is_some_and(|c| c.contains(s))
                        || creates.get(s).is_some_and(|c| c.contains(r))
                        || config
                            .peers
                            .get(s)
                            .is_some_and(|p| p.iter().any(|x| x == r))
                }
            }
        };
        let scoped = |handler: &str, sender: Option<&str>| -> bool {
            registered_by
                .get(handler)
                .into_iter()
                .flatten()
                .any(|r| reaches(sender, r.as_deref()))
        };
        let all_handlers: Vec<String> = handlers.keys().cloned().collect();
        let handlers_for = |code: Option<i64>, sender: Option<&str>| -> Vec<String> {
            handlers
                .iter()
                .filter(|(_, codes)| match code {
                    Some(code) => codes.contains(&None) || codes.contains(&Some(code)),
                    None => true,
                })
                .filter(|(h, _)| scoped(h, sender))
                .map(|(h, _)| h.clone())
                .collect()
        };

        let mut edges: BTreeMap<String, Vec<Out>> = BTreeMap::new();
        let mut site_outs: BTreeMap<String, SiteOuts> = BTreeMap::new();
        for (name, f) in &module.functions {
            let out = edges.entry(name.clone()).or_default();
            let sites = site_outs.entry(name.clone()).or_default();
            let dispatch = config.event_dispatch.contains(name);
            let sender = config.send.contains_key(name);
            let in_machinery = machinery(name);
            let sender_widget = widget_of(&f.unit);
            for (n, call) in f.calls.iter().enumerate() {
                let start = out.len();
                if call.callee == "lv_event_get_code" {
                    sites.0.push(Vec::new());
                    continue;
                }
                let carry = in_machinery || forwards(name, &call.args, &call.callee, &event_params);
                let constant_codes = match config.send.get(&call.callee).map(|&i| call.args.get(i))
                {
                    Some(Some(Arg::Int(code))) => Some(vec![*code]),
                    Some(Some(Arg::Ints(codes))) => Some(codes.clone()),
                    _ => None,
                };
                match config.send.get(&call.callee).map(|&i| call.args.get(i)) {
                    // Constant codes: the sender's body, and the handlers
                    // of each code, dispatching it.
                    Some(Some(Arg::Int(_) | Arg::Ints(_))) => {
                        for code in constant_codes.unwrap_or_default() {
                            let mut body = Out::new(format!("{}#body", call.callee), Edge::Call);
                            body.sets = Some(code);
                            body.guard = call.codes.clone();
                            out.push(body);
                            for h in handlers_for(Some(code), sender_widget) {
                                let mut e = Out::new(h, Edge::Send);
                                e.sets = Some(code);
                                e.guard = call.codes.clone();
                                out.push(e);
                            }
                        }
                    }
                    // A computed code from widget code: the sender's body
                    // and that widget's reachable handlers.
                    Some(_) if sender_widget.is_some() => {
                        let mut body = Out::new(format!("{}#body", call.callee), Edge::Call);
                        body.guard = call.codes.clone();
                        out.push(body);
                        for h in handlers_for(None, sender_widget) {
                            let mut e = Out::new(h, Edge::Send);
                            e.guard = call.codes.clone();
                            out.push(e);
                        }
                    }
                    _ => {
                        // An animation removal goes to the removal
                        // specialised for the animations it can match.
                        let keys = match animations.delete_key(module, name, f, n) {
                            Some(key) => Some(vec![key]),
                            None => animations.start_keys(name, f, n),
                        };
                        let targets: Vec<String> = match keys {
                            Some(keys) => keys
                                .into_iter()
                                .map(|key| {
                                    let to = format!("{}{}", call.callee, key.suffix());
                                    animation_requests.insert((call.callee.clone(), key));
                                    to
                                })
                                .collect(),
                            None => vec![call.callee.clone()],
                        };
                        for to in targets {
                            let mut e = Out::new(to, Edge::Call);
                            e.guard = call.codes.clone();
                            e.carry = carry;
                            out.push(e);
                        }
                    }
                }
                if config.event_dispatch.contains(&call.callee) && !sender && !dispatch {
                    for h in &handlers_for(None, sender_widget) {
                        let mut e = Out::new(h.clone(), Edge::Send);
                        e.guard = call.codes.clone();
                        e.carry = carry;
                        out.push(e);
                    }
                }
                let registration = config.register_event.contains_key(&call.callee);
                for arg in &call.args {
                    if let Arg::Function(g) = arg {
                        let immediate = caller_edges.iter().any(|(from, to, kind)| {
                            from == name && to == g && *kind == Edge::Indirect
                        });
                        if !(registration && handlers.contains_key(g)) && !immediate {
                            out.push(Out::new(g.clone(), Edge::Schedule));
                        }
                    }
                }
                sites.0.push(out[start..].to_vec());
            }
            for r in &f.refs {
                out.push(Out::new(r.clone(), Edge::Schedule));
            }
            for (slot, stored) in &f.stores {
                if let Stored::Function(g) = stored {
                    let kind = match caller_slot(slot) {
                        Some(CallerSlot::Immediate) => Edge::Indirect,
                        _ => Edge::Schedule,
                    };
                    out.push(Out::new(g.clone(), kind));
                }
            }
            if dispatch {
                sites.1 = vec![Vec::new(); f.indirect.len()];
            } else {
                for indirect in &f.indirect {
                    let start = out.len();
                    // A slot no LVGL code writes holds NULL or a callback
                    // installed through `sys`, which is that code's
                    // obligation: no edge.
                    let targets: Vec<String> = match &indirect.target {
                        Target::Slot(slot) if caller_slot(slot).is_some() => Vec::new(),
                        Target::Slot(slot) => slot_funcs
                            .get(slot)
                            .into_iter()
                            .flatten()
                            .cloned()
                            .collect(),
                        Target::Param(_) => Vec::new(), // via the callers' flows
                        Target::Unknown => by_signature
                            .get(indirect.signature.as_str())
                            .into_iter()
                            .flatten()
                            .map(|g| (*g).to_owned())
                            .collect(),
                    };
                    let deleted_slot = match (&indirect.target, &config.animation) {
                        (Target::Slot(slot), Some(animation)) => *slot == animation.deleted_slot,
                        _ => false,
                    };
                    for g in targets {
                        let carry =
                            in_machinery || forwards(name, &indirect.args, &g, &event_params);
                        let mut e = Out::new(g.clone(), Edge::Indirect);
                        e.guard = indirect.codes.clone();
                        e.carry = carry;
                        e.deleted_slot = deleted_slot;
                        out.push(e);
                    }
                    sites.1.push(out[start..].to_vec());
                }
            }
        }
        for (from, to) in flow_edges {
            edges
                .entry(from)
                .or_default()
                .push(Out::new(to, Edge::Indirect));
        }
        for (from, to, kind) in &caller_edges {
            edges
                .entry(from.clone())
                .or_default()
                .push(Out::new(to.clone(), *kind));
        }

        // Deletions of the function's own new object: direct calls only.
        for (name, own) in &config.own_deletions {
            for call in &own.calls {
                if !edges
                    .get(name)
                    .is_some_and(|o| o.iter().any(|o| o.to == *call && o.kind == Edge::Call))
                {
                    return Err(format!(
                        "audit.toml: [own_deletions.{name}] {name} does not call {call}"
                    ));
                }
            }
        }

        // Calls that cannot happen in a context: the callee specialised
        // for that caller.
        for (name, inf) in &config.infeasible {
            let (from, to) = call_pair(&inf.context)?;
            if !edges
                .get(from)
                .is_some_and(|o| o.iter().any(|o| o.to == to))
            {
                return Err(format!(
                    "audit.toml: [infeasible.{name}] {from} does not call {to}"
                ));
            }
            for c in &inf.calls {
                if !edges.get(to).is_some_and(|o| o.iter().any(|o| o.to == *c)) {
                    return Err(format!(
                        "audit.toml: [infeasible.{name}] {to} does not call {c}"
                    ));
                }
            }
            let special = format!("{to}#infeasible({name})");
            specialise(&mut edges, &mut site_outs, to, &special, |o| {
                (!(inf.calls.contains(&o.to) && o.kind == Edge::Call)).then(|| o.clone())
            });
            for o in outs_mut(&mut edges, &mut site_outs, from) {
                if o.to == to {
                    o.to = special.clone();
                }
            }
        }
        if let Some(construction) = &config.construction {
            specialise_construction(module, construction, &mut edges, &mut site_outs)?;
        }
        // Animation removals: the chain of functions down to the one that
        // runs `deleted_cb`, specialised for each key, with only the deleted
        // callbacks of animations the key can match.
        let mut animation_nodes: BTreeMap<String, AnimationKey> = BTreeMap::new();
        if let Some(animation) = &config.animation {
            for (callee, key) in &animation_requests {
                let chain = if *callee == animation.delete {
                    &animation.delete_carry
                } else {
                    &animation.start_carry
                };
                if chain.first() != Some(callee) {
                    return Err(format!(
                        "audit.toml: [animation] the carry list of {callee} must start with it"
                    ));
                }
                let suffix = key.suffix();
                for x in chain {
                    let special = format!("{x}{suffix}");
                    specialise(&mut edges, &mut site_outs, x, &special, |o| {
                        if o.deleted_slot && !animations.admits_deleted(key, &o.to, module) {
                            return None;
                        }
                        let mut o = o.clone();
                        if chain.contains(&o.to) && matches!(o.kind, Edge::Call | Edge::Indirect) {
                            o.to = format!("{}{suffix}", o.to);
                        }
                        Some(o)
                    });
                    animation_nodes.insert(special, key.clone());
                }
            }
        }

        // A sender's code is its parameter: called on its own (or with a
        // computed code), it reaches every handler.
        for sender in config.send.keys() {
            if let Some(body) = edges.get(sender).cloned() {
                edges.insert(format!("{sender}#body"), body);
                let out = edges.get_mut(sender).unwrap();
                out.extend(all_handlers.iter().map(|h| Out::new(h.clone(), Edge::Send)));
            }
        }
        for out in edges.values_mut() {
            out.sort();
            out.dedup();
        }

        let sinks: BTreeSet<String> = config.sinks.iter().cloned().collect();
        for sink in &sinks {
            if !module.functions.contains_key(sink) {
                return Err(format!(
                    "audit.toml: sink {sink} is not defined in the LVGL sources"
                ));
            }
        }
        let deleting: BTreeSet<String> = config.deleting_sinks.iter().cloned().collect();
        if let Some(extra) = deleting.difference(&sinks).next() {
            return Err(format!("audit.toml: deleting sink {extra} is not a sink"));
        }
        Ok(Graph {
            edges,
            site_outs,
            caller_slot_funcs,
            slots: slot_funcs,
            sinks,
            deleting,
            handlers,
            animations,
            animation_nodes,
        })
    }

    /// The per-site edges of a graph node (specialised nodes have their
    /// own; `#body` nodes use their function's).
    pub(crate) fn site_outs_of(&self, node: &str) -> Option<&SiteOuts> {
        self.site_outs
            .get(node)
            .or_else(|| self.site_outs.get(node.split('#').next().unwrap_or(node)))
    }

    /// Exclusive if a sink is reachable now; raw if the call schedules a
    /// deletion (it runs later from `lv_timer_handler`, without the crate's
    /// structural checks); shared otherwise. A scheduled callback that only
    /// shrinks or reorders runs in that exclusive context and is harmless.
    pub fn verdict(&self, start: &str) -> Verdict {
        // A scheduled deletion makes the call raw even if it is also
        // exclusive: the deletion runs later without the structural checks.
        let all = [Edge::Call, Edge::Indirect, Edge::Send, Edge::Schedule];
        if let Some(path) = self.search_scheduled(start, &all, &self.deleting) {
            return Verdict::Raw(path);
        }
        if let Some(path) = self.path(start, &[Edge::Call, Edge::Indirect, Edge::Send]) {
            return Verdict::Exclusive(path);
        }
        Verdict::Shared
    }

    /// A path to a sink that takes at least one `Schedule` edge.
    fn search_scheduled(
        &self,
        start: &str,
        kinds: &[Edge],
        sinks: &BTreeSet<String>,
    ) -> Option<Vec<String>> {
        type State<'a> = (&'a str, bool);
        let mut previous: BTreeMap<State, State> = BTreeMap::new();
        let first: State = (start, false);
        let mut queue = VecDeque::from([first]);
        let mut seen = BTreeSet::from([first]);
        while let Some(state) = queue.pop_front() {
            let (node, scheduled) = state;
            if sinks.contains(node) && !scheduled {
                continue; // reached now: exclusive, not scheduled
            }
            if scheduled && sinks.contains(node) {
                let mut path = vec![node.to_owned()];
                let mut at = state;
                while let Some(p) = previous.get(&at) {
                    path.push(p.0.to_owned());
                    at = *p;
                }
                path.reverse();
                return Some(path);
            }
            for out in self.edges.get(node).into_iter().flatten() {
                if !kinds.contains(&out.kind) {
                    continue;
                }
                let next: State = (out.to.as_str(), scheduled || out.kind == Edge::Schedule);
                if seen.insert(next) {
                    previous.insert(next, state);
                    queue.push_back(next);
                }
            }
        }
        None
    }

    /// Whether an exclusive call can delete objects (its receiver included).
    pub fn deletes(&self, start: &str) -> bool {
        self.deletes_except(start, &[])
    }

    /// Like [`deletes`](Graph::deletes), without the direct calls of
    /// `start` to `own` (`[own_deletions]`).
    pub fn deletes_except(&self, start: &str, own: &[String]) -> bool {
        self.search_skipping(
            start,
            None,
            &[Edge::Call, Edge::Indirect, Edge::Send],
            &self.deleting,
            own,
        )
        .is_some()
    }

    /// Shortest path from `start` (dispatching `code`, if known) to a sink
    /// through `kinds` edges.
    fn path_from(&self, start: &str, code: Option<i64>, kinds: &[Edge]) -> Option<Vec<String>> {
        self.search(start, code, kinds, &self.sinks)
    }

    fn search(
        &self,
        start: &str,
        code: Option<i64>,
        kinds: &[Edge],
        sinks: &BTreeSet<String>,
    ) -> Option<Vec<String>> {
        self.search_skipping(start, code, kinds, sinks, &[])
    }

    /// [`search`](Graph::search) without the direct calls of `start` to
    /// `skip`.
    fn search_skipping(
        &self,
        start: &str,
        code: Option<i64>,
        kinds: &[Edge],
        sinks: &BTreeSet<String>,
        skip: &[String],
    ) -> Option<Vec<String>> {
        type State<'a> = (&'a str, Option<i64>);
        let mut previous: BTreeMap<State, State> = BTreeMap::new();
        let first: State = (start, code);
        let mut queue = VecDeque::from([first]);
        let mut seen = BTreeSet::from([first]);
        while let Some(state) = queue.pop_front() {
            let (node, code) = state;
            if sinks.contains(node) {
                let mut path = vec![node.to_owned()];
                let mut at = state;
                while let Some(p) = previous.get(&at) {
                    path.push(p.0.to_owned());
                    at = *p;
                }
                path.reverse();
                return Some(path);
            }
            for out in self.edges.get(node).into_iter().flatten() {
                if !kinds.contains(&out.kind) {
                    continue;
                }
                if node == start && out.kind == Edge::Call && skip.contains(&out.to) {
                    continue;
                }
                if code
                    .zip(out.guard.as_ref())
                    .is_some_and(|(code, guard)| !guard.contains(&code))
                {
                    continue;
                }
                let next_code = match (out.sets, out.carry) {
                    (Some(c), _) => Some(c),
                    (None, true) => code,
                    (None, false) => None,
                };
                let next: State = (out.to.as_str(), next_code);
                if seen.insert(next) {
                    previous.insert(next, state);
                    queue.push_back(next);
                }
            }
        }
        None
    }

    fn path(&self, start: &str, kinds: &[Edge]) -> Option<Vec<String>> {
        self.path_from(start, None, kinds)
    }

    /// Event codes whose handlers reach a sink (`None`: handlers registered
    /// for every code).
    pub fn deleting_codes(&self) -> BTreeSet<Option<i64>> {
        let mut codes = BTreeSet::new();
        for (handler, registered) in &self.handlers {
            for code in registered {
                if self
                    .path_from(handler, *code, &[Edge::Call, Edge::Indirect, Edge::Send])
                    .is_some()
                {
                    codes.insert(*code);
                }
            }
        }
        codes
    }

    /// Handlers registered for `code` or for every code.
    pub fn handlers_of(&self, code: i64) -> impl Iterator<Item = &str> {
        self.handlers
            .iter()
            .filter(move |(_, codes)| codes.contains(&None) || codes.contains(&Some(code)))
            .map(|(h, _)| h.as_str())
    }

    /// The functions that run when safe code sends `code` to an object
    /// through `sender`: the sender's own body (class event callbacks,
    /// bubbling) and every handler registered for the code.
    fn send_roots(&self, sender: &str, code: i64) -> Vec<String> {
        let mut roots = vec![format!("{sender}#body")];
        roots.extend(self.handlers_of(code).map(str::to_owned));
        roots
    }

    /// A path to a sink when `code` is sent through `sender`, if any.
    pub fn send_deletes(&self, sender: &str, code: i64) -> Option<Vec<String>> {
        let kinds = [Edge::Call, Edge::Indirect, Edge::Send];
        self.send_roots(sender, code)
            .iter()
            .find_map(|root| self.search(root, Some(code), &kinds, &self.sinks))
    }

    /// Whether code that runs for `code` sent through `sender` reads the
    /// event parameter: a call to one of `getters` from a function that has
    /// the event (reached through edges that forward it), in a block that
    /// can run for `code`. Returns the getters reached and a witness.
    pub fn param_reads(
        &self,
        module: &Module,
        sender: &str,
        code: i64,
        getters: &[String],
        checked: &[String],
    ) -> Option<(BTreeSet<String>, Vec<String>)> {
        let mut found: BTreeSet<String> = BTreeSet::new();
        let mut witness: Option<Vec<String>> = None;
        let mut previous: BTreeMap<&str, &str> = BTreeMap::new();
        let roots = self.send_roots(sender, code);
        let mut seen: BTreeSet<&str> = roots.iter().map(String::as_str).collect();
        let mut queue: VecDeque<&str> = roots.iter().map(String::as_str).collect();
        while let Some(node) = queue.pop_front() {
            if getters.iter().chain(checked).any(|g| g == node) {
                continue; // the call itself was counted (or is checked)
            }
            // `#body` and specialised nodes run their base function's code.
            let function = module.functions.get(node.split('#').next().unwrap_or(node));
            for call in function.into_iter().flat_map(|f| &f.calls) {
                if getters.contains(&call.callee)
                    && call.codes.as_ref().is_none_or(|c| c.contains(&code))
                {
                    found.insert(call.callee.clone());
                    if witness.is_none() {
                        let mut path = vec![call.callee.clone(), node.to_owned()];
                        let mut at = node;
                        while let Some(p) = previous.get(at) {
                            path.push((*p).to_owned());
                            at = p;
                        }
                        path.reverse();
                        witness = Some(path);
                    }
                }
            }
            // Only edges that forward this event: nested sends make new
            // events, whose parameters their senders provide.
            for out in self.edges.get(node).into_iter().flatten() {
                if !matches!(out.kind, Edge::Call | Edge::Indirect)
                    || !out.carry
                    || out.sets.is_some()
                    || out.guard.as_ref().is_some_and(|g| !g.contains(&code))
                {
                    continue;
                }
                if seen.insert(&out.to) {
                    previous.insert(&out.to, node);
                    queue.push_back(&out.to);
                }
            }
        }
        witness.map(|w| (found, w))
    }

    /// Functions of a slot that reach a sink, with the witness, for review.
    pub fn deleting_slot_functions(&self, slot: &str) -> Vec<(String, Vec<String>)> {
        self.slots
            .get(slot)
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some((
                    f.clone(),
                    self.path(f, &[Edge::Call, Edge::Indirect, Edge::Send])?,
                ))
            })
            .collect()
    }

    /// The witness from a handler to a sink, for review.
    pub fn handler_path(&self, handler: &str) -> Option<Vec<String>> {
        self.path(handler, &[Edge::Call, Edge::Indirect, Edge::Send])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AuditConfig {
        toml::from_str(
            r#"
sinks = ["tree::obj_delete_core"]
deleting_sinks = ["tree::obj_delete_core"]
event_dispatch = ["lv_event_send"]
[send]
lv_obj_send_event = 1
[register_event]
lv_obj_add_event_cb = [1, 2]
"#,
        )
        .unwrap()
    }

    #[test]
    fn classifies_by_reachable_sinks() {
        let mut m = Module::default();
        m.add_ir(
            "tree",
            r#"
define dso_local void @lv_obj_delete(ptr noundef %0) {
  call void @obj_delete_core(ptr %0)
  ret void
}
define internal void @obj_delete_core(ptr noundef %0) {
  ret void
}
define dso_local void @lv_obj_delete_async(ptr noundef %0) {
  call void @lv_async_call(ptr noundef @async_cb, ptr %0)
  ret void
}
define internal void @async_cb(ptr noundef %0) {
  call void @lv_obj_delete(ptr %0)
  ret void
}
define dso_local void @lv_obj_send_event(ptr noundef %0, i32 noundef %1, ptr noundef %2) {
  call void @lv_event_send(ptr %0)
  ret void
}
define dso_local void @lv_event_send(ptr noundef %0) {
  %3 = getelementptr inbounds nuw %struct._lv_event_dsc_t, ptr %0, i32 0, i32 0
  %4 = load ptr, ptr %3, align 8
  call void %4(ptr noundef %0)
  ret void
}
define dso_local void @lv_msgbox_add_close_button(ptr noundef %0) {
  %2 = call ptr @lv_obj_add_event_cb(ptr %0, ptr noundef @close_cb, i32 noundef 10, ptr null)
  ret void
}
define internal void @close_cb(ptr noundef %0) {
  call void @lv_obj_delete(ptr %0)
  ret void
}
define dso_local void @lv_obj_set_size(ptr noundef %0) {
  call void @lv_obj_send_event(ptr %0, i32 noundef 41, ptr null)
  ret void
}
define dso_local void @lv_obj_click(ptr noundef %0) {
  call void @lv_obj_send_event(ptr %0, i32 noundef 10, ptr null)
  ret void
}
define dso_local void @lv_anim_set_deleted_cb(ptr noundef %0, ptr noundef %1) {
  %3 = getelementptr inbounds nuw %struct._lv_anim_t, ptr %0, i32 0, i32 5
  store ptr %1, ptr %3, align 8
  ret void
}
define dso_local void @remove_anim(ptr noundef %0) {
  %3 = getelementptr inbounds nuw %struct._lv_anim_t, ptr %0, i32 0, i32 5
  %4 = load ptr, ptr %3, align 8
  call void %4(ptr noundef %0)
  ret void
}
define dso_local void @harmless(ptr noundef %0) {
  ret void
}
define dso_local void @lv_anim_setup(ptr noundef %0) {
  call void @lv_anim_set_deleted_cb(ptr noundef %0, ptr noundef @harmless)
  ret void
}
define dso_local void @lv_display_delete(ptr noundef %0) {
  call void @obj_delete_core(ptr %0)
  ret void
}
define dso_local void @use_display_delete(ptr noundef %0) {
  store ptr @lv_display_delete, ptr %0, align 8
  ret void
}
"#,
            &[],
        );
        let graph = Graph::build(&m, &config()).unwrap();
        assert_eq!(
            graph.verdict("lv_obj_delete"),
            Verdict::Exclusive(vec!["lv_obj_delete".into(), "tree::obj_delete_core".into()])
        );
        assert!(matches!(
            graph.verdict("lv_obj_delete_async"),
            Verdict::Raw(_)
        ));
        // Installing a deleting handler is not itself a deletion.
        assert_eq!(graph.verdict("lv_msgbox_add_close_button"), Verdict::Shared);
        // A send reaches only handlers of its code.
        assert_eq!(graph.verdict("lv_obj_set_size"), Verdict::Shared);
        assert!(matches!(
            graph.verdict("lv_obj_click"),
            Verdict::Exclusive(_)
        ));
        // The sender itself, with any code, can reach every handler.
        assert!(matches!(
            graph.verdict("lv_obj_send_event"),
            Verdict::Exclusive(_)
        ));
        assert_eq!(graph.deleting_codes(), BTreeSet::from([Some(10)]));
        // An indirect call reaches only what its slot can hold, although a
        // deleting function of the same signature has its address taken.
        assert_eq!(graph.verdict("remove_anim"), Verdict::Shared);
    }

    #[test]
    fn animation_removals_reach_only_the_animations_they_match() {
        use super::super::identity::tests::{ANIMATION_CONFIG, animation_module};
        let m = animation_module();
        let config: AuditConfig = toml::from_str(ANIMATION_CONFIG).unwrap();
        let graph = Graph::build(&m, &config).unwrap();
        let exclusive = |f: &str| matches!(graph.verdict(f), Verdict::Exclusive(_));
        // `deleted_bad` belongs to animations whose `exec_cb` is `exec_b`
        // and whose `var` is NULL.
        assert!(!exclusive("lv_stop_a"));
        assert!(exclusive("lv_stop_b"));
        // No `exec_cb` and a `var` of unknown type: every animation.
        assert!(exclusive("lv_stop_all"));
        // A `var` of another struct type.
        assert!(!exclusive("lv_stop_d"));
        // Starting replaces the animations with the same `exec_cb` and
        // `var`, unless `early_apply` is off.
        assert!(!exclusive("lv_setup_a"));
        assert!(exclusive("lv_setup_bad"));
        assert!(!exclusive("lv_setup_quiet"));
        // A local whose address escapes can be anything.
        assert!(exclusive("lv_setup_escaping"));
        // The removal itself, called with unknown arguments.
        assert!(exclusive("lv_anim_delete"));
    }

    #[test]
    fn infeasible_calls_are_removed_only_in_their_context() {
        let mut m = Module::default();
        m.add_ir(
            "t",
            r#"
define internal void @obj_delete_core(ptr noundef %0) {
  ret void
}
define dso_local void @lv_group_remove_obj(ptr noundef %0) {
  call void @obj_delete_core(ptr %0)
  ret void
}
define dso_local void @lv_group_add_obj(ptr noundef %0) {
  call void @lv_group_remove_obj(ptr %0)
  ret void
}
define dso_local void @lv_obj_class_init_obj(ptr noundef %0) {
  call void @lv_group_add_obj(ptr %0)
  ret void
}
define dso_local void @lv_tabview_add_tab(ptr noundef %0) {
  call void @lv_group_add_obj(ptr %0)
  ret void
}
"#,
            &[],
        );
        let entry = r#"
sinks = ["t::obj_delete_core"]
[infeasible.fresh]
context = "lv_obj_class_init_obj -> lv_group_add_obj"
calls = ["lv_group_remove_obj"]
why = "test"
"#;
        let config: AuditConfig = toml::from_str(entry).unwrap();
        let graph = Graph::build(&m, &config).unwrap();
        assert_eq!(graph.verdict("lv_obj_class_init_obj"), Verdict::Shared);
        assert!(matches!(
            graph.verdict("lv_tabview_add_tab"),
            Verdict::Exclusive(_)
        ));
        assert!(matches!(
            graph.verdict("lv_group_add_obj"),
            Verdict::Exclusive(_)
        ));
        // Entries that do not match the call graph are errors.
        for wrong in [
            entry.replace("lv_obj_class_init_obj ->", "lv_group_remove_obj ->"),
            entry.replace("calls = [\"lv_group_remove_obj\"]", "calls = [\"lv_free\"]"),
            entry.replace(" -> lv_group_add_obj", ""),
        ] {
            let config: AuditConfig = toml::from_str(&wrong).unwrap();
            assert!(Graph::build(&m, &config).is_err(), "{wrong}");
        }
    }

    #[test]
    fn own_deletions_do_not_consume_but_other_paths_do() {
        let mut m = Module::default();
        m.add_ir(
            "t",
            r#"
define internal void @obj_delete_core(ptr noundef %0) {
  ret void
}
define dso_local void @lv_obj_delete(ptr noundef %0) {
  call void @obj_delete_core(ptr %0)
  ret void
}
define dso_local ptr @lv_box_create(ptr noundef %0) {
  call void @lv_obj_delete(ptr %0)
  ret ptr null
}
define dso_local ptr @lv_other_create(ptr noundef %0) {
  call void @lv_obj_delete(ptr %0)
  call void @obj_delete_core(ptr %0)
  ret ptr null
}
"#,
            &[],
        );
        let entry = r#"
sinks = ["t::obj_delete_core"]
deleting_sinks = ["t::obj_delete_core"]
[own_deletions.lv_box_create]
calls = ["lv_obj_delete"]
why = "test"
[own_deletions.lv_other_create]
calls = ["lv_obj_delete"]
why = "test"
"#;
        let config: AuditConfig = toml::from_str(entry).unwrap();
        let graph = Graph::build(&m, &config).unwrap();
        let own = |name: &str| &config.own_deletions[name].calls[..];
        // Still exclusive; consuming only through another path.
        assert!(matches!(
            graph.verdict("lv_box_create"),
            Verdict::Exclusive(_)
        ));
        assert!(graph.deletes("lv_box_create"));
        assert!(!graph.deletes_except("lv_box_create", own("lv_box_create")));
        assert!(graph.deletes_except("lv_other_create", own("lv_other_create")));
        // An entry naming a call the function does not make is an error.
        let wrong = entry.replace("calls = [\"lv_obj_delete\"]", "calls = [\"lv_free\"]");
        let config: AuditConfig = toml::from_str(&wrong).unwrap();
        assert!(Graph::build(&m, &config).is_err());
    }

    #[test]
    fn parameter_reads_are_found_in_specialised_nodes() {
        let mut m = Module::default();
        m.add_ir(
            "t",
            r#"
define internal void @obj_delete_core(ptr noundef %0) {
  ret void
}
define dso_local ptr @lv_event_get_param(ptr noundef %0) {
  ret ptr null
}
define dso_local void @lv_group_remove_obj(ptr noundef %0) {
  call void @obj_delete_core(ptr %0)
  ret void
}
define dso_local void @lv_group_add_obj(ptr noundef %0) {
  %2 = call ptr @lv_event_get_param(ptr noundef %0)
  call void @lv_group_remove_obj(ptr %0)
  ret void
}
define dso_local void @lv_obj_class_init_obj(ptr noundef %0, i32 noundef %1) {
  call void @lv_group_add_obj(ptr %0)
  ret void
}
"#,
            &[],
        );
        let config: AuditConfig = toml::from_str(
            r#"
sinks = ["t::obj_delete_core"]
[send]
lv_obj_class_init_obj = 1
[infeasible.fresh]
context = "lv_obj_class_init_obj -> lv_group_add_obj"
calls = ["lv_group_remove_obj"]
why = "test"
"#,
        )
        .unwrap();
        let graph = Graph::build(&m, &config).unwrap();
        // The sender reaches `lv_group_add_obj` only through its
        // specialised node, whose own calls still read the parameter.
        let getters = ["lv_event_get_param".to_owned()];
        let (found, witness) = graph
            .param_reads(&m, "lv_obj_class_init_obj", 7, &getters, &[])
            .expect("the specialised node reads the parameter");
        assert!(found.contains("lv_event_get_param"));
        assert!(
            witness
                .iter()
                .any(|n| n == "lv_group_add_obj#infeasible(fresh)"),
            "{witness:?}"
        );
    }

    const CONSTRUCTION_IR: &str = r#"
%struct._lv_obj_t = type { ptr }
%struct._lv_obj_class_t = type { ptr, ptr }
@lv_obj_class = dso_local constant { ptr, ptr } { ptr null, ptr @obj_constructor }, align 8
@lv_a_class = dso_local constant { ptr, ptr } { ptr @lv_obj_class, ptr @a_constructor }, align 8
@lv_bad_class = dso_local constant { ptr, ptr } { ptr @lv_obj_class, ptr @bad_constructor }, align 8
@slot = dso_local global ptr null, align 8
define dso_local void @sink() {
  ret void
}
define dso_local void @other() {
  ret void
}
define internal void @obj_constructor(ptr noundef %0, ptr noundef %1) {
  ret void
}
define internal void @a_constructor(ptr noundef %0, ptr noundef %1) {
  ret void
}
define internal void @bad_constructor(ptr noundef %0, ptr noundef %1) {
  call void @sink()
  ret void
}
define dso_local ptr @lv_obj_class_create_obj(ptr noundef %0, ptr noundef %1) {
  ret ptr null
}
define internal void @lv_obj_construct(ptr noundef %0, ptr noundef %1) {
  %3 = alloca ptr, align 8
  %4 = alloca ptr, align 8
  store ptr %0, ptr %3, align 8
  store ptr %1, ptr %4, align 8
  %5 = load ptr, ptr %4, align 8
  %6 = getelementptr inbounds nuw %struct._lv_obj_t, ptr %5, i32 0, i32 0
  %7 = load ptr, ptr %6, align 8
  %8 = load ptr, ptr %3, align 8
  call void @lv_obj_construct(ptr noundef %8, ptr noundef %5)
  %9 = getelementptr inbounds nuw %struct._lv_obj_class_t, ptr %7, i32 0, i32 1
  %10 = load ptr, ptr %9, align 8
  call void %10(ptr noundef %8, ptr noundef %5)
  ret void
}
define dso_local void @lv_obj_class_init_obj(ptr noundef %0) {
  call void @lv_obj_construct(ptr noundef null, ptr noundef %0)
  ret void
}
define dso_local ptr @lv_a_create(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  %7 = icmp eq ptr %6, null
  br i1 %7, label %8, label %9

8:
  ret ptr null

9:
  %10 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %10)
  %11 = load ptr, ptr %3, align 8
  ret ptr %11
}
define dso_local ptr @lv_bad_create(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_bad_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  ret ptr %6
}
define dso_local ptr @lv_a_meddle(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  call void @other()
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  ret ptr %6
}
define dso_local ptr @lv_a_store(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  %7 = getelementptr inbounds nuw %struct._lv_obj_t, ptr %6, i32 0, i32 0
  store ptr @lv_bad_class, ptr %7, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  ret ptr %6
}
define dso_local ptr @lv_a_loop(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  br label %6

6:
  %7 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %7)
  %8 = icmp eq ptr %7, null
  br i1 %8, label %6, label %9

9:
  ret ptr %7
}
define dso_local ptr @lv_a_escaped(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  store ptr %3, ptr @slot, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  ret ptr %6
}
"#;

    #[test]
    fn construction_runs_only_the_constructors_of_the_class_built() {
        let mut m = Module::default();
        m.add_ir(
            "t",
            CONSTRUCTION_IR,
            &[("lv_*_class".to_owned(), "_lv_obj_class_t".to_owned())],
        );
        let entry = r#"
sinks = ["sink"]
[construction]
create = "lv_obj_class_create_obj"
init = "lv_obj_class_init_obj"
construct = "t::lv_obj_construct"
class_structure = "_lv_obj_class_t"
base_field = 0
constructor_field = 1
why = "test"
"#;
        let config: AuditConfig = toml::from_str(entry).unwrap();
        let graph = Graph::build(&m, &config).unwrap();
        let exclusive = |f: &str| matches!(graph.verdict(f), Verdict::Exclusive(_));
        // An `a` runs its own and `lv_obj`'s constructors, not `bad`'s.
        assert_eq!(graph.verdict("lv_a_create"), Verdict::Shared);
        assert!(exclusive("lv_bad_create"));
        // A call or a store through a pointer between the creation and
        // `init` could change the class; so could a loop running `init`
        // again, or a write through the local's escaped address.
        assert!(exclusive("lv_a_meddle"));
        assert!(exclusive("lv_a_store"));
        assert!(exclusive("lv_a_loop"));
        assert!(exclusive("lv_a_escaped"));
        // Without the table, every constructor is reachable.
        let plain: AuditConfig = toml::from_str("sinks = [\"sink\"]").unwrap();
        let graph = Graph::build(&m, &plain).unwrap();
        assert!(matches!(
            graph.verdict("lv_a_create"),
            Verdict::Exclusive(_)
        ));
    }

    const PLAIN_CREATION_IR: &str = r#"
%struct._lv_obj_t = type { ptr }
@lv_a_class = dso_local constant { ptr, ptr } { ptr null, ptr null }, align 8
@slot = dso_local global ptr null, align 8
define dso_local void @other(ptr noundef %0) {
  ret void
}
define dso_local ptr @lv_obj_class_create_obj(ptr noundef %0, ptr noundef %1) {
  ret ptr null
}
define dso_local void @lv_obj_class_init_obj(ptr noundef %0) {
  ret void
}
define dso_local ptr @lv_p_arc(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  br label %10

10:
  br label %11

11:
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_intrinsics(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  %8 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  call void @llvm.lifetime.start.p0(i64 8, ptr %8)
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  call void @llvm.memcpy.p0.p0.i64(ptr align 8 %8, ptr align 8 %3, i64 8, i1 false)
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  call void @llvm.lifetime.end.p0(i64 8, ptr %8)
  ret ptr %7
}
define dso_local ptr @lv_p_asm(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  call void asm sideeffect "cpsid i (disable)", "~{memory}"()
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_memset(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6a = load ptr, ptr %3, align 8
  call void @llvm.memset.p0.i64(ptr align 8 %6a, i8 0, i64 8, i1 false)
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_memcpy_store(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  %8 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  call void @llvm.memcpy.p0.p0.i64(ptr align 8 %7, ptr align 8 %8, i64 8, i1 false)
  ret ptr %7
}
define dso_local ptr @lv_p_atomic(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  %8 = alloca i32, align 4
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %9 = atomicrmw add ptr %8, i32 1 seq_cst, align 4
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_compare_exchange(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  %8 = alloca i32, align 4
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %9 = cmpxchg ptr %8, i32 0, i32 1 seq_cst seq_cst, align 4
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_fence(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  fence seq_cst
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_function_address(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %8 = ptrtoint ptr @other to i64
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_unreachable_calls(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  br label %20

10:
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  br label %20

20:
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_init_first_on_path(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  br label %30

10:
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  br label %40

30:
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  br label %10

40:
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_init_first_in_text(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_extra_call(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %6b = load ptr, ptr %3, align 8
  call void @other(ptr noundef %6b)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_branch(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6a = load ptr, ptr %3, align 8
  %6c = icmp eq ptr %6a, null
  br i1 %6c, label %12, label %13

12:
  %8 = load ptr, ptr %3, align 8
  ret ptr %8

13:
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_second_create(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %5b = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_store(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6a = load ptr, ptr %3, align 8
  %6g = getelementptr inbounds nuw %struct._lv_obj_t, ptr %6a, i32 0, i32 0
  store ptr @lv_a_class, ptr %6g, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_other_parent(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  store ptr null, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_other_return(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %2, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_escaped(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  %8 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  store ptr %3, ptr %8, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_parent_escaped(ptr noundef %0) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  %8 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  store ptr %2, ptr %8, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_null_parent(ptr noundef %0) {
  %3 = alloca ptr, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef null)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local ptr @lv_p_two_parameters(ptr noundef %0, i32 noundef %1) {
  %2 = alloca ptr, align 8
  %3 = alloca ptr, align 8
  store ptr %0, ptr %2, align 8
  %4 = load ptr, ptr %2, align 8
  %5 = call ptr @lv_obj_class_create_obj(ptr noundef @lv_a_class, ptr noundef %4)
  store ptr %5, ptr %3, align 8
  %6 = load ptr, ptr %3, align 8
  call void @lv_obj_class_init_obj(ptr noundef %6)
  %7 = load ptr, ptr %3, align 8
  ret ptr %7
}
define dso_local void @lv_p_void(ptr noundef %0) {
  ret void
}
"#;

    #[test]
    fn plain_creation_accepts_only_create_then_init() {
        let mut m = Module::default();
        m.add_ir("t", PLAIN_CREATION_IR, &[]);
        let config: AuditConfig = toml::from_str(
            r#"
sinks = []
[construction]
create = "lv_obj_class_create_obj"
init = "lv_obj_class_init_obj"
construct = "lv_obj_class_init_obj"
class_structure = "_lv_obj_class_t"
base_field = 0
constructor_field = 1
why = "test"
"#,
        )
        .unwrap();
        let c = config.construction.as_ref().unwrap();
        let plain = |name: &str| plain_creation(&m.functions[name], c);
        // The shape of `lv_arc_create` at `-O0`, with its empty blocks.
        assert_eq!(plain("lv_p_arc").as_deref(), Some("lv_a_class"));
        // The effects of the model that a creation function may keep:
        // lifetime markers and a copy into a local.
        assert_eq!(plain("lv_p_intrinsics").as_deref(), Some("lv_a_class"));
        let rejected = [
            "lv_p_extra_call",         // `lv_list_create` sets a flex flow
            "lv_p_branch",             // `lv_obj_create` checks for NULL
            "lv_p_second_create",      // a message box makes more than one object
            "lv_p_store",              // a store through a pointer
            "lv_p_other_parent",       // the parent is not the parameter
            "lv_p_null_parent",        // no parent at all
            "lv_p_other_return",       // returns a value that is not the object
            "lv_p_escaped",            // the address of the object local escapes
            "lv_p_parent_escaped",     // the address of the parent local escapes
            "lv_p_two_parameters",     // more than the parent
            "lv_p_void",               // creates nothing
            "lv_p_asm",                // inline assembly is not modelled
            "lv_p_memset",             // `llvm.memset` is not modelled
            "lv_p_memcpy_store",       // `llvm.memcpy` into the object is a store
            "lv_p_atomic",             // `atomicrmw` is not modelled
            "lv_p_compare_exchange",   // `cmpxchg` is not modelled
            "lv_p_fence",              // `fence` is not modelled
            "lv_p_function_address",   // the address of a function escapes
            "lv_p_unreachable_calls",  // the calls sit in a block that never runs
            "lv_p_init_first_on_path", // `init` runs before `create`
            "lv_p_init_first_in_text", // `init` comes before `create`
        ];
        // Collect every wrong acceptance, to see which check each case needs.
        let accepted: Vec<&str> = rejected
            .into_iter()
            .filter(|name| plain(name).is_some())
            .collect();
        assert!(accepted.is_empty(), "accepted: {accepted:?}");
    }

    #[test]
    fn event_code_guards_prune_paths_of_other_codes() {
        let mut m = Module::default();
        m.add_ir(
            "w",
            r#"
@lv_dropdown_class = dso_local constant { ptr, ptr, ptr, ptr } { ptr null, ptr null, ptr null, ptr @lv_dropdown_event }, align 8
define internal void @lv_dropdown_event(ptr noundef %0, ptr noundef %1) {
  %3 = alloca ptr, align 8
  %4 = alloca i32, align 4
  store ptr %1, ptr %3, align 8
  %5 = load ptr, ptr %3, align 8
  %6 = call i32 @lv_event_get_code(ptr noundef %1)
  store i32 %6, ptr %4, align 4
  %7 = load i32, ptr %4, align 4
  %8 = icmp eq i32 %7, 14
  br i1 %8, label %9, label %10

9:                                                ; preds = %2
  call void @lv_dropdown_open(ptr noundef %0)
  br label %13

10:                                               ; preds = %2
  %11 = load i32, ptr %4, align 4
  switch i32 %11, label %13 [
    i32 15, label %12
  ]

12:
  call void @lv_obj_invalidate(ptr noundef %0)
  br label %13

13:
  ret void
}
define dso_local void @lv_dropdown_open(ptr noundef %0) {
  call void @lv_obj_move_to_index(ptr %0)
  ret void
}
define dso_local void @lv_obj_move_to_index(ptr noundef %0) {
  ret void
}
define dso_local void @lv_obj_invalidate(ptr noundef %0) {
  ret void
}
define dso_local void @lv_obj_event_base(ptr noundef %0, ptr noundef %1) {
  %3 = getelementptr inbounds nuw %struct._lv_obj_class_t, ptr %0, i32 0, i32 3
  %4 = load ptr, ptr %3, align 8
  call void %4(ptr noundef %0, ptr noundef %1)
  ret void
}
define dso_local void @lv_obj_send_event(ptr noundef %0, i32 noundef %1, ptr noundef %2) {
  call void @lv_obj_event_base(ptr noundef %0, ptr noundef %0)
  ret void
}
define dso_local void @lv_obj_focus(ptr noundef %0) {
  call void @lv_obj_send_event(ptr %0, i32 noundef 14, ptr null)
  ret void
}
define dso_local void @lv_obj_set_size(ptr noundef %0) {
  call void @lv_obj_send_event(ptr %0, i32 noundef 15, ptr null)
  ret void
}
define dso_local void @lv_anim_set_exec_cb(ptr noundef %0, ptr noundef %1) {
  %3 = getelementptr inbounds nuw %struct._lv_anim_t, ptr %0, i32 0, i32 1
  store ptr %1, ptr %3, align 8
  ret void
}
define dso_local void @lv_anim_start(ptr noundef %0) {
  %3 = getelementptr inbounds nuw %struct._lv_anim_t, ptr %0, i32 0, i32 1
  %4 = load ptr, ptr %3, align 8
  call void %4(ptr noundef %0)
  ret void
}
define internal void @deleting_exec(ptr noundef %0) {
  call void @lv_obj_move_to_index(ptr %0)
  ret void
}
define internal void @plain_exec(ptr noundef %0) {
  ret void
}
define dso_local void @lv_screen_slide(ptr noundef %0) {
  call void @lv_anim_set_exec_cb(ptr noundef %0, ptr noundef @deleting_exec)
  call void @lv_anim_start(ptr noundef %0)
  ret void
}
define dso_local void @lv_obj_fade(ptr noundef %0) {
  call void @lv_anim_set_exec_cb(ptr noundef %0, ptr noundef @plain_exec)
  call void @lv_anim_start(ptr noundef %0)
  ret void
}
"#,
            &[("lv_*_class".into(), "_lv_obj_class_t".into())],
        );
        let mut config = config();
        config.sinks = vec!["lv_obj_move_to_index".into()];
        config.deleting_sinks = vec!["lv_obj_move_to_index".into()];
        config.caller_slots = BTreeMap::from([("_lv_anim_t.1".into(), CallerSlot::Immediate)]);
        let graph = Graph::build(&m, &config).unwrap();
        // FOCUSED (14) opens the list; SIZE_CHANGED (15) does not.
        assert!(matches!(
            graph.verdict("lv_obj_focus"),
            Verdict::Exclusive(_)
        ));
        assert_eq!(graph.verdict("lv_obj_set_size"), Verdict::Shared);
        // An animation runs its own callbacks, not every animation's.
        assert!(matches!(
            graph.verdict("lv_screen_slide"),
            Verdict::Exclusive(_)
        ));
        assert_eq!(graph.verdict("lv_obj_fade"), Verdict::Shared);
    }
}

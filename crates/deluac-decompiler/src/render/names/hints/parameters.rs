//! Combine argument roles with the stronger evidence from direct field
//! stores. An incoming parameter and a later local can share a register.
use super::{library, receivers::Owners, Binding, Hints, Uses};
use std::collections::{HashMap, HashSet};

impl Hints<'_, '_> {
  pub(super) fn incoming_names(
    &self,
    uses: &mut Uses<'_>,
    owners: &Owners<'_>,
    reserved: &HashSet<String>,
    claimed: &HashSet<&str>,
  ) -> HashMap<usize, String> {
    let node = self.node;
    // A generic role seen only in this scope can displace a more
    // useful name in a nested function. Count it when checking for
    // conflicting uses, then keep only specific roles for captures
    // and parameters with a default.
    uses.parameters.retain(|r, role| {
      node.parameter_names.unchanged.contains(*r) && !node.captured.contains(*r)
        || !matches!(*role, Some("tbl" | "key" | "value" | "items"))
    });

    let mut names = HashMap::new();
    let receiver = self.receiver
      && self.readable
      && node.parameter_names.unchanged.contains(0)
      && !reserved.contains("self");
    if receiver && !uses.parameters.contains_key(&0) {
      names.insert(0, "self".into());
    }
    // These hints must not displace a stronger name, even when its
    // parameter or the local that claims it occurs later in the source.
    let available = |name: &str| {
      !reserved.contains(name)
        && !claimed.contains(name)
        && !node.parameter_names.fields.contains(&Some(name))
    };
    for (&r, &role) in &uses.parameters {
      let Some(name) = role else { continue };
      if node.parameter_names.unchanged.contains(r)
        || available(name)
          && !uses
            .parameters
            .iter()
            .any(|(&other, &hint)| other != r && hint == role)
      {
        names.insert(r, name.to_owned());
      }
    }
    let callback = uses.callback().map(|r| (r, "callback"));
    for (r, name) in callback.into_iter().chain(uses.field_roles()) {
      if available(name) && !names.values().any(|other| other == name) {
        names.entry(r).or_insert_with(|| name.to_owned());
      }
    }
    for (r, &field) in node.parameter_names.fields.iter().enumerate() {
      let Some(mut name) = field else { continue };
      if self.readable && name == "__index" {
        // A prototype supplies its own index. Using that same
        // parameter as the metatable in a dotted declaration is
        // stronger evidence for a receiver than the field name alone.
        let prototype = owners.is_prototype(&Binding {
          owner: None,
          slot: r,
        });
        name = if !prototype {
          "fallback"
        } else if r == 0 && receiver && uses.parameters.get(&0) == Some(&Some(library::METATABLE)) {
          "self"
        } else {
          "prototype"
        };
      }
      names.insert(r, name.to_owned());
    }

    names
  }
}

//! Atomic, revision-checked edits. One Editor is the authority for one scene session.
use crate::{Error, Instance, Region, Scene, Transform, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Supported operations; design/physics edits are deliberately absent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Set an instance's parent-relative pose without changing its parent.
    SetInstanceTransform {
        /// Stable instance ID.
        instance_id: String,
        /// Complete replacement pose.
        transform: Transform,
    },
    /// Add a rectangular planning region in scene or parent coordinates.
    CreateRegion {
        /// Complete region definition.
        region: Region,
    },
    /// Update a region's pose and size without reparenting it.
    SetRegionBounds {
        /// Stable region ID.
        region_id: String,
        /// Complete parent-relative pose.
        transform: Transform,
        /// Positive X width and Z depth.
        size_xz_m: [f64; 2],
    },
    /// Declare or explicitly rebind an attachment/selection. Runtime bindings cannot be overwritten.
    SetDependency {
        /// Complete binding declaration.
        dependency: crate::dependencies::Dependency,
    },
    /// Atomically register a complete assembly's guards; existing runtime guards remain immutable.
    SetDependencies {
        /// Nonempty, uniquely identified dependency declarations.
        dependencies: Vec<crate::dependencies::Dependency>,
    },
    /// Remove an attachment/selection explicitly. Runtime detachment requires an adapter.
    RemoveDependency {
        /// Existing binding identity.
        dependency_id: String,
    },
    /// Install or rebind the complete policy as one checked edit.
    SetNonPenetration {
        /// Explicit surface revisions, conditions and current phase.
        policy: crate::non_penetration::Policy,
    },
    /// Enter a declared phase only if the current fit satisfies its rules.
    SetNonPenetrationPhase {
        /// Declared phase identity.
        phase: String,
    },
    /// Commit authored display tracks without changing machine or layout state.
    SetAnimation {
        /// OI timeline with instance or component keys.
        animation: serde_json::Value,
    },
    /// Replace a flat portable workspace under the normal revision guard.
    ReplaceOi {
        /// Complete portable OI document.
        document: serde_json::Value,
    },
    /// Restore the preceding committed edit as a new revision.
    Undo {},
    /// Reapply the next undone edit as a new revision.
    Redo {},
}

/// Versioned request shared by clients; no separate UI mutation path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// Contract version.
    pub schema_version: String,
    /// Stable identity for retries within this editor session.
    pub command_id: String,
    /// Prevent accidental routing to the wrong scene.
    pub scene_id: String,
    /// Optimistic concurrency precondition.
    pub expected_scene_revision: u64,
    /// Requested change.
    pub action: Operation,
}
impl Command {
    /// Decode a strict command, returning a structured error for unknown operations/fields.
    pub fn from_json(json: &str) -> Result<Self, Error> {
        serde_json::from_str(json).map_err(|e| Error::new("COMMAND_DECODE", "$", &e.to_string()))
    }
}

/// Receipt for the original successful application; retries return this exact receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    /// Original command ID.
    pub command_id: String,
    /// Scene identity.
    pub scene_id: String,
    /// Revision immediately before this command.
    pub previous_scene_revision: u64,
    /// Revision produced by this command, not necessarily the current head on retry.
    pub scene_revision: u64,
}

/// Advertised editing scope for clients.
#[derive(Debug, Clone, Serialize)]
pub struct Capabilities {
    /// Command/snapshot contract version.
    pub schema_version: &'static str,
    /// Exact supported operation names.
    pub operations: [&'static str; 12],
    /// Supported region coordinate frames.
    pub region_frames: [&'static str; 2],
    /// Whether this session has an earlier edit.
    pub can_undo: bool,
    /// Whether this session has an undone edit.
    pub can_redo: bool,
    /// Whether edits are permitted in this session now.
    pub edits_enabled: bool,
    /// This editor never performs CAD or physics edits.
    pub physical_geometry_edits: bool,
    /// Surface attachment frames are not yet supported.
    pub surface_relative_regions: bool,
}

#[derive(Clone)]
struct Layout {
    document: Option<Box<Scene>>,
    animation: Option<serde_json::Value>,
    instances: Vec<Instance>,
    regions: Vec<Region>,
    dependencies: Vec<crate::dependencies::Dependency>,
}
impl Layout {
    fn capture(scene: &Scene, document: bool) -> Self {
        Self {
            document: document.then(|| Box::new(scene.clone())),
            animation: scene.animation.clone(),
            instances: scene.instances.clone(),
            regions: scene.regions.clone(),
            dependencies: scene.dependencies.clone(),
        }
    }
    fn restore(&self, scene: &mut Scene) {
        if let Some(previous) = &self.document {
            *scene = (**previous).clone();
        }
        scene.animation = self.animation.clone();
        scene.instances = self.instances.clone();
        scene.regions = self.regions.clone();
        scene.dependencies = self.dependencies.clone();
    }
}

/// In-memory single-scene authority. Serialize access through &mut self (or a service mutex).
/// Receipt/history persistence and session recovery belong to the persistence layer.
pub struct Editor {
    scene: Scene,
    past: Vec<Layout>,
    future: Vec<Layout>,
    receipts: HashMap<String, (Command, Receipt)>,
    simulation_active: bool,
}
impl Editor {
    /// Start a fresh editing session from a validated snapshot.
    pub fn new(scene: Scene) -> Result<Self, Error> {
        scene.validate()?;
        Ok(Self {
            scene,
            past: Vec::new(),
            future: Vec::new(),
            receipts: HashMap::new(),
            simulation_active: false,
        })
    }

    /// Install a host-validated publication as an undo/redo barrier while retaining
    /// prior layout retry receipts. Artifact/dependency validation belongs to the host.
    pub fn publication_checkpoint(&self, scene: Scene) -> Result<Self, Error> {
        if self.simulation_active {
            return Err(Error::new(
                "SIMULATION_ACTIVE",
                "scene",
                "Pause before publishing",
            ));
        }
        if scene.id != self.scene.id || self.scene.revision.checked_add(1) != Some(scene.revision) {
            return Err(Error::new(
                "REVISION_CONFLICT",
                "scene",
                "Publication must advance this scene exactly once",
            ));
        }
        crate::non_penetration::check_publication(&self.scene, &scene)?;
        let mut next = Self::new(scene)?;
        next.receipts = self.receipts.clone();
        Ok(next)
    }

    /// Read authoritative current state; callers cannot mutate it behind revision checks.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Commit verified physical motion as a layout history barrier. Keep prior
    /// command receipts so a retried edit cannot move the scene a second time.
    pub fn advance_motion(
        &mut self,
        request: &crate::non_penetration::sweep::SweepRequest,
    ) -> Result<crate::non_penetration::sweep::MotionReport, Error> {
        if self.simulation_active {
            return Err(Error::new(
                "SIMULATION_ACTIVE",
                "scene",
                "Simulation owns the pose",
            ));
        }
        let report = self.scene.advance_motion(request)?;
        if report.accepted_fraction > 0. {
            self.past.clear();
            self.future.clear();
        }
        Ok(report)
    }

    /// Host-provided lifecycle gate. Does not start, stop or detect an external simulation.
    pub fn set_simulation_active(&mut self, active: bool) {
        self.simulation_active = active;
    }

    /// Report supported operations and whether the runtime gate currently permits edits.
    pub fn capabilities(&self) -> Capabilities {
        Capabilities {
            schema_version: SCHEMA_VERSION,
            operations: [
                "set_animation",
                "replace_oi",
                "set_instance_transform",
                "create_region",
                "set_region_bounds",
                "undo",
                "redo",
                "set_dependency",
                "set_dependencies",
                "remove_dependency",
                "set_non_penetration",
                "set_non_penetration_phase",
            ],
            region_frames: ["scene", "parent"],
            can_undo: !self.past.is_empty(),
            can_redo: !self.future.is_empty(),
            edits_enabled: !self.simulation_active,
            physical_geometry_edits: false,
            surface_relative_regions: false,
        }
    }

    /// Apply a complete validated transition or leave scene, history and receipts unchanged.
    /// Successful command IDs are reserved for the lifetime of this Editor.
    pub fn apply(&mut self, command: Command) -> Result<Receipt, Error> {
        crate::identifier(&command.command_id, "command_id")?;
        if let Some((original, receipt)) = self.receipts.get(&command.command_id) {
            return if original == &command {
                Ok(receipt.clone())
            } else {
                Err(Error::new(
                    "COMMAND_ID_REUSED",
                    "command_id",
                    "Successful command ID already has a different payload",
                ))
            };
        }
        if command.schema_version != SCHEMA_VERSION {
            return Err(Error::new(
                "SCHEMA",
                "schema_version",
                "Unsupported command version",
            ));
        }
        if command.scene_id != self.scene.id {
            return Err(Error::new(
                "SCENE",
                "scene_id",
                "Command targets a different scene",
            ));
        }
        if self.simulation_active {
            return Err(Error::new(
                "SIMULATION_ACTIVE",
                "action",
                "Pause simulation before editing",
            ));
        }
        if command.expected_scene_revision != self.scene.revision {
            return Err(Error::new(
                "REVISION_CONFLICT",
                "expected_scene_revision",
                &format!("Expected current revision {}", self.scene.revision),
            ));
        }
        let revision = self.scene.revision.checked_add(1).ok_or_else(|| {
            Error::new(
                "REVISION_OVERFLOW",
                "revision",
                "Revision counter exhausted",
            )
        })?;
        let mut candidate = self.scene.clone();
        match &command.action {
            Operation::SetAnimation { animation } => candidate.animation = Some(animation.clone()),
            Operation::SetNonPenetration { policy } => {
                candidate.schema_version = "0.3.0".into();
                candidate.non_penetration = Some(policy.clone());
            }
            Operation::SetNonPenetrationPhase { phase } => {
                let policy = candidate.non_penetration.as_mut().ok_or_else(|| {
                    Error::new(
                        "NON_PENETRATION_BINDING",
                        "non_penetration",
                        "No policy installed",
                    )
                })?;
                policy.phase.clone_from(phase);
            }
            Operation::ReplaceOi { document } => {
                if candidate.non_penetration.is_some()
                    || !candidate.regions.is_empty()
                    || !candidate.dependencies.is_empty()
                    || candidate
                        .instances
                        .iter()
                        .any(|i| i.parent_id.is_some() || i.asset_version.is_some())
                    || candidate.assets.iter().any(|a| {
                        a.filesystem_version.is_some()
                            || a.semantics.is_some()
                            || a.color_rgb.is_some()
                    })
                {
                    return Err(Error::new("NON_PORTABLE","scene","Cannot replace native hierarchy, regions, bindings or versioned assets with a portable document"));
                }
                candidate = crate::oi::import(&document.to_string(), &candidate.id)?;
            }
            Operation::SetInstanceTransform {
                instance_id,
                transform,
            } => {
                let instance = candidate
                    .instances
                    .iter_mut()
                    .find(|i| &i.id == instance_id)
                    .ok_or_else(|| Error::new("REFERENCE", "instance_id", "Unknown instance"))?;
                instance.transform = transform.clone();
            }
            Operation::CreateRegion { region } => candidate.regions.push(region.clone()),
            Operation::SetRegionBounds {
                region_id,
                transform,
                size_xz_m,
            } => {
                let region = candidate
                    .regions
                    .iter_mut()
                    .find(|r| &r.id == region_id)
                    .ok_or_else(|| Error::new("REFERENCE", "region_id", "Unknown region"))?;
                region.transform = transform.clone();
                region.size_xz_m = *size_xz_m;
            }
            Operation::SetDependency { dependency } => {
                candidate.schema_version = "0.3.0".into();
                if let Some(existing) = candidate
                    .dependencies
                    .iter_mut()
                    .find(|d| d.id == dependency.id)
                {
                    *existing = dependency.clone();
                } else {
                    candidate.dependencies.push(dependency.clone());
                }
            }
            Operation::SetDependencies { dependencies } => {
                let mut ids = std::collections::HashSet::new();
                if dependencies.is_empty() || dependencies.iter().any(|d| !ids.insert(&d.id)) {
                    return Err(Error::new(
                        "RUNTIME_BINDING",
                        "dependencies",
                        "Provide nonempty uniquely identified dependencies",
                    ));
                }
                candidate.schema_version = "0.3.0".into();
                for dependency in dependencies {
                    if let Some(existing) = candidate
                        .dependencies
                        .iter_mut()
                        .find(|d| d.id == dependency.id)
                    {
                        *existing = dependency.clone();
                    } else {
                        candidate.dependencies.push(dependency.clone());
                    }
                }
            }
            Operation::RemoveDependency { dependency_id } => {
                let index = candidate
                    .dependencies
                    .iter()
                    .position(|d| &d.id == dependency_id)
                    .ok_or_else(|| Error::new("REFERENCE", dependency_id, "Unknown dependency"))?;
                candidate.dependencies.remove(index);
            }
            Operation::Undo {} => self
                .past
                .last()
                .ok_or_else(|| Error::new("NOTHING_TO_UNDO", "action", "No preceding edit"))?
                .restore(&mut candidate),
            Operation::Redo {} => self
                .future
                .last()
                .ok_or_else(|| Error::new("NOTHING_TO_REDO", "action", "No undone edit"))?
                .restore(&mut candidate),
        }
        candidate.revision = revision;
        for binding in self
            .scene
            .dependencies
            .iter()
            .filter(|d| d.kind.runtime_bound())
        {
            if candidate.dependencies.iter().find(|d| d.id == binding.id) != Some(binding) {
                return Err(Error::new(
                    "RUNTIME_ADAPTER_REQUIRED",
                    &binding.id,
                    "A runtime owner must detach or refresh this binding; no adapter is installed",
                ));
            }
        }
        candidate.validate_world_frames()?;
        // Only document boundaries need a geometry archive in undo history.
        let document = match &command.action {
            Operation::ReplaceOi { .. }
            | Operation::SetNonPenetration { .. }
            | Operation::SetNonPenetrationPhase { .. } => true,
            Operation::Undo {} => self.past.last().is_some_and(|l| l.document.is_some()),
            Operation::Redo {} => self.future.last().is_some_and(|l| l.document.is_some()),
            _ => false,
        };
        let previous = Layout::capture(&self.scene, document);
        match command.action {
            Operation::Undo {} => {
                self.past.pop();
                self.future.push(previous);
            }
            Operation::Redo {} => {
                self.future.pop();
                self.past.push(previous);
            }
            _ => {
                self.past.push(previous);
                self.future.clear();
            }
        }
        let receipt = Receipt {
            command_id: command.command_id.clone(),
            scene_id: self.scene.id.clone(),
            previous_scene_revision: self.scene.revision,
            scene_revision: revision,
        };
        self.scene = candidate;
        self.receipts
            .insert(command.command_id.clone(), (command, receipt.clone()));
        Ok(receipt)
    }
}

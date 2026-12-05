# Logical scene items

Snapshot `0.4.0` adds an optional `items` inventory. Each item describes one placed object or assembly instance, not an asset type:

```json
{
  "items": [
    {
      "id": "robot-1",
      "name": "robot arm_1",
      "instance_ids": ["turret-1", "upper-1", "forearm-1", "wrist-1", "left-finger-1", "right-finger-1"]
    }
  ]
}
```

Each referenced instance must exist and belong to at most one item. Item IDs must be unique and distinct from instance/region IDs. Empty memberships, repeated members and dangling references are rejected atomically. Unlisted instances remain individual items. Two arms have separate item IDs and component memberships, even when they share source assets or names. Regions remain separate planning entities.

`parent_id` describes coordinate frames, **not** item membership: a lamp parented to a table can remain a separate logical item. Membership does not change transforms, asset versions, geometry, joint declarations, runtime ownership, or physical behavior.

## Declare membership in an existing workspace

Use the existing revision-checked command interface (Python, SDK or MCP). `set_items` replaces the complete inventory, so preserve any existing entries you want to keep. It is discoverable through scene capabilities and obeys the same read-only, revision, retry and runtime gates as other commands.

```python
from forma_client import Client


def declare_arm(client: Client, scene_id: str, component_ids: list[str], command_id: str) -> None:
    """Declare one explicit arm item without changing its component placement."""
    scene = client.snapshot(scene_id)
    items = [item for item in scene.get("items", []) if item["id"] != "robot-1"]
    items.append({"id": "robot-1", "name": "robot arm_1", "instance_ids": component_ids})
    client.command(scene_id, scene["revision"], {"operation": "set_items", "items": items}, command_id=command_id)
```

Call this with the actual declared component IDs. A room or fixed environment that is part of a single source mesh cannot be split into separate logical objects by presentation metadata; author separate source instances first. Existing scenes without item metadata remain valid and are not automatically regrouped.

Successful inventory commands upgrade the snapshot to 0.4.0 and can be undone/redone. Save/reopen preserves the inventory. Publications and dependency commands retain 0.4.0 and its items. Use a dashboard supporting 0.4.0; older consumers reject the new version explicitly.

The dashboard shows exact loaded geometry in static item previews, preserves distinct instances, expands components for inspection/editing, and highlights assembly selections in 3D and plan views. Selecting an assembly does not issue a move or runtime command. To edit a component, expand Components and select it. Item names/membership are currently declared through the native snapshot or command interface, rather than a new GUI grouping editor.

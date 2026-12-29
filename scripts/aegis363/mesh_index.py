"""Losslessly index repeated XYZ vertices for the offline Aegis recordings."""


def indexed(values: list[float]) -> list[list[float] | list[int]]:
    """Return a flat vertex table and indices preserving triangle corner order."""
    if len(values) % 9:
        raise ValueError("Expected full XYZ triangles")
    table: dict[tuple[float, float, float], int] = {}
    indices: list[int] = []
    stream = iter(values)
    for vertex in zip(stream, stream, stream, strict=True):
        indices.append(table.setdefault(vertex, len(table)))
    return [[value for vertex in table for value in vertex], indices]

"""Cross-check native sweep work against the geometry being packaged."""

from typing import Any


def verify_work(work: dict[str, Any], products: dict[str, int], context: str,
                *, substeps: int | None = None) -> None:
    """Require all face products, counting a whole-stroke box proof only once."""
    if not products or work.keys() != products.keys():
        missing = sorted(products.keys() - work.keys())
        extra = sorted(work.keys() - products.keys())
        raise ValueError(f"{context} missing {missing}, unexpected {extra}")
    if substeps is not None and (type(substeps) is not int or substeps < 1):
        raise ValueError(f"{context} invalid sweep subdivision")
    for pair, product in products.items():
        stats = work[pair]
        visits = stats.get("node_visits")
        rules = stats.get("rules")
        possible = stats.get("possible_pairs")
        if type(visits) is not int or visits < 0:
            raise ValueError(f"{context} invalid node count for {pair}")
        # Only the installation guard can prove a whole stroke by disjoint
        # boxes. All other checks visit at least one BVH node per span.
        spans = substeps or 1
        if substeps is not None and visits == 0:
            spans = 1
            if stats.get("queries") != 0 or stats.get("candidates") != 0:
                raise ValueError(f"{context} inconsistent box proof for {pair}")
        elif visits < spans:
            raise ValueError(f"{context} incomplete traversal for {pair}")
        if (type(product) is not int or product <= 0 or type(rules) is not int
                or rules != spans or type(possible) is not int or possible != product * spans):
            raise ValueError(f"{context} incomplete triangle coverage for {pair}, "
                             f"expected {product} pairs over {spans} span(s)")

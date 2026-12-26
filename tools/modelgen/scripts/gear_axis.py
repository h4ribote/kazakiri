"""Finds the hinge axis and angle that carry a landing gear leg from its lowered to its stowed direction."""
import argparse
import math


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def unit(v):
    return [x / math.sqrt(dot(v, v)) for x in v]


def turn(v, axis, angle):
    c, s, k = math.cos(angle), math.sin(angle), dot(axis, v)
    w = cross(axis, v)
    return [v[i] * c + w[i] * s + axis[i] * k * (1 - c) for i in range(3)]


def solve(pivot, foot, stowed):
    """Returns the axis nearest to X, and the angle in radians, that turn the leg from the foot onto the stowed direction."""
    leg = [f - p for f, p in zip(foot, pivot)]
    before, after = unit(leg), unit(stowed)
    change = [b - a for a, b in zip(before, after)]
    size = dot(change, change)
    if size < 1e-12:
        raise SystemExit("error: the leg already points in the stowed direction")
    # Every axis that maps one direction onto the other is perpendicular to their difference.
    axis = [x - change[0] / size * c for x, c in zip((1.0, 0.0, 0.0), change)]
    if dot(axis, axis) < 1e-12:
        raise SystemExit("error: the directions differ only along X, so no axis near X exists")
    axis = unit(axis)
    a, b = ([x - dot(v, axis) * k for x, k in zip(v, axis)] for v in (before, after))
    return axis, math.atan2(dot(axis, cross(a, b)), dot(a, b))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    vector = {"type": float, "nargs": 3, "metavar": ("X", "Y", "Z")}
    parser.add_argument("--pivot", required=True, help="hinge position", **vector)
    parser.add_argument("--foot", required=True, help="lower end of the lowered leg", **vector)
    parser.add_argument("--stowed", required=True, help="direction of the stowed leg", **vector)
    parser.add_argument("--wheel", help="wheel center with the leg lowered; prints where it ends up", **vector)
    args = parser.parse_args()
    axis, angle = solve(args.pivot, args.foot, args.stowed)
    print("axis", [round(v, 4) for v in axis], "angle", round(math.degrees(angle), 2))
    if args.wheel:
        moved = turn([w - p for w, p in zip(args.wheel, args.pivot)], axis, angle)
        print("wheel stowed at", [round(p + m, 3) for p, m in zip(args.pivot, moved)], "axle", [round(v, 3) for v in turn([1.0, 0.0, 0.0], axis, angle)])


if __name__ == "__main__":
    main()

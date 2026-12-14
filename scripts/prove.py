"""Arithmetic models for PvPlayer. Run with Python 3 and z3-solver 4.13.4.0.

Each query asks for a violating input. An unknown result fails the run.
Models use mathematical integers, not floating point or Win32 objects.
"""
from z3 import And, If, Ints, Not, Or, Solver, sat, unsat


def prove(name, given, claim):
    solver = Solver()
    solver.set(timeout=10000)
    solver.add(given)
    assert solver.check() == sat, name + " empty domain"
    solver.add(Not(claim))
    result = solver.check()
    if result != unsat:
        detail = solver.model() if result == sat else solver.reason_unknown()
        raise RuntimeError((name, result, detail))
    print("UNSAT", name)


def least(x, y):
    return If(x < y, x, y)


def most(x, y):
    return If(x > y, x, y)


# src/timecode.rs. A label cycle is ten minutes. Count skipped labels
# independently from the minute number, not via the forward expression.
f, origin, delta = Ints("f origin delta")
for nominal in (30, 60):
    skip = nominal // 15
    short = 60 * nominal - skip
    cycle = 600 * nominal - 9 * skip
    day = 144 * cycle
    a = Ints("actual")[0]
    label = a + skip * (9 * (a / cycle) + most(a % cycle - skip, 0) / short)
    minute = label / (nominal * 60)
    frame = label % nominal
    second = (label / nominal) % 60
    decoded = label - skip * (minute - minute / 10)
    domain = And(a >= 0, a < day)
    prove(f"df-{nominal}-legal", domain,
          And(label < 86400 * nominal,
              Or(minute % 10 == 0, second > 0, frame >= skip)))
    prove(f"df-{nominal}-inverse", domain, decoded == a)
    # Compose the inverse with the source-origin translation separately.
    prove(f"df-{nominal}-source", And(f >= 0, origin >= 0, origin < day),
          ((origin + f % day) % day + day - origin) % day == f % day)
    def wrap(x):
        return If(x > day // 2, x - day, If(x < -day // 2, x + day, x))

    wrapped = wrap(delta)
    prove(f"df-{nominal}-offset", And(delta > -day, delta < day),
          And(wrapped >= -day // 2, wrapped <= day // 2, wrapped == -wrap(-delta),
              (wrapped - delta) % day == 0))

# src/layers.rs. Cursor::read consumes at most the current plane group.
# The largest legal frame and sequence still fit a signed stream_cb offset.
size, count, left, requested = Ints("size count left requested")
prove("stream-length", And(size > 0, size <= 64 * 1024**2 * 16,
                            count > 0, count <= 510000),
      And(size * count > 0, size * count < 2**63))
take = least(requested, size - left)
prove("frame-read", And(size > 0, left >= 0, left < size, requested > 0),
      And(take > 0, take <= requested, left + take <= size,
          Or(left + take == size, take == requested)))

# src/prefs.rs. y is the top of a visible 30 DIP trigger. The editor
# begins at 86 and ends 63 DIP before the bottom. Test both flip branches.
h, y, n, focus = Ints("h y n focus")
valid = And(h >= 416, y >= 71, y < h - 78, n >= 1)
above, below = y - 12, h - y - 42
flip = And(below < least(n, 8) * 32 + 8, above > below)
room = If(flip, above, below)
rows = least(least(n, 8), most(1, (room - 8) / 32))
height = rows * 32 + 8
top = If(flip, y - 4 - height, y + 34)
prove("popup-contained", valid, And(rows >= 1, rows <= n,
      top >= 8, top + height <= h - 8,
      Or(top + height <= y - 4, top >= y + 34)))
begin = Ints("begin")[0]
start = least(most(least(begin, focus), focus + 1 - rows), n - rows)
prove("keyboard-focus-visible", And(valid, begin >= 0, focus >= 0, focus < n),
      And(start >= 0, start <= focus, focus < start + rows, start + rows <= n))

# src/main.rs. A fitting right-hand expansion may translate the owner.
x, desktop, width, extra = Ints("x desktop width extra")
new_x = most(0, least(x, desktop - width - extra))
prove("panel-fits", And(width >= 640, extra >= 256, extra <= 384,
                        width + extra <= desktop, x >= 0, x + width <= desktop),
      And(new_x >= 0, new_x + width + extra <= desktop, new_x <= x,
          x - new_x <= extra, (width + extra) / 2 >= extra))

# Reproduce the previous modulo expression before the tie fix. at exactly half a day the closest signed offset is tied.
# Both directions choose the negative representative of the same residue.
day = 24 * 86400
solver = Solver()
solver.add(delta >= 0, delta < day)
a = (delta + day // 2) % day - day // 2
b = (-delta + day // 2) % day - day // 2
solver.add(a != -b)
assert solver.check() == sat
assert solver.model()[delta].as_long() == day // 2
print("SAT old non-antisymmetric offset, 24 fps half day =", solver.model()[delta])
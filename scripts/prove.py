"""Arithmetic models for PvPlayer. Run with Python 3 and z3-solver 4.13.4.0.

Each query asks for a violating input. An unknown result fails the run.
Models use mathematical integers, not floating point or Win32 objects.
"""
from z3 import And, Bools, If, Ints, Not, Or, Solver, sat, unsat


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
# src/session.rs, src/inspect.rs. Model the low 50 bits by Euclidean
# remainder. request_id receives either 2**50 or 2**51 as base.
serial, other = Ints("serial other")
limit = 2**50
ids = And(serial >= 0, serial < 2**64, other >= 0, other < 2**64)
seek, probe = limit + serial % limit, 2 * limit + other % limit
prove("command-routing", ids,
      And(717_000_005 < seek, seek < probe, probe < 2**52))
prove("seek-id-wrap", ids,
      And(seek != limit + (seek + 1) % limit, seek + 1 < 2**64))
prove("no-reuse-within-window", And(ids, serial < other, other - serial < limit),
      seek != limit + other % limit)


def witness(name, condition, *terms):
    solver = Solver()
    solver.add(condition)
    if solver.check() != sat:
        raise RuntimeError(name)
    print("SAT", name, *(solver.model().eval(t) for t in terms))


witness("old scope/seek collision after increments",
        And(serial >= 0, 1000 + serial == 717_000_005), serial)
witness("old scope/probe collision at zero-based request",
        And(serial >= 0, 600_000_000 + serial == 717_000_005), serial)

# A request is a snapped integral CFR frame. Positions use 1/1000 frame.
# job=1 denotes a matching-session, successfully enqueued exact seek.
# job=2 is a frame step, job=0 includes cancellation, proxy, timeout or error.
# Crucial assumption for the pending branch: the core executes the accepted
# command successfully. No assertion about GPU presentation or liveness.
job, sent, target, pos = Ints("job sent target pos")
paused, seeking, eof, video, settled = Bools("paused seeking eof video settled")
valid = And(job >= 0, job <= 2, sent >= 0, target >= 0, pos >= 0)
landed = And(paused, Not(seeking), Not(eof), video,
             pos > target * 1000 - 400, pos < target * 1000 + 400)
reuse = And(job == 1, sent == target, If(settled, landed, Not(eof)))
issued = If(reuse, 0, 1)
effective = If(reuse, If(settled, (pos + 500) / 1000, sent), target)
prove("release-last-target", valid, effective == target)
prove("landed-frame-idempotence", And(valid, job == 1, sent == target,
      settled, paused, Not(seeking), Not(eof), video, pos == target * 1000),
      issued == 0)
prove("release-fallback", And(valid, Or(job != 1, sent != target, eof,
      And(settled, Or(seeking, Not(paused), Not(video))))), issued == 1)
witness("old unconditional duplicate on frame",
        And(valid, settled, landed, sent == target, target == 171,
            pos == 171000, job == 1, issued < 1), target)

# Two adjacent microsecond timestamps on opposite sides of a 24 fps boundary.
t, u = Ints("t u")
witness("old rounded-ms thumbnail collision (us)",
        And(t >= 0, u == t + 1, t * 24 < 1000000, u * 24 >= 1000000,
            (t + 500) / 1000 == (u + 500) / 1000), t, u)

# src/preview.rs. For ordered measured columns, the midpoint tie belongs
# to the left sample. The chosen index must be in range and nearest.
i, a, b = Ints("i a b")
choice = If(i - a <= b - i, a, b)
prove("strip-nearest", And(0 <= a, a <= i, i <= b, b < n, n <= 1536),
      And(choice >= 0, choice < n, If(choice == a, i - a <= b - i, b - i < i - a)))
# src/studio.rs. Before reading a different frame, drop the cache key.
# A short read into a resized byte buffer cannot leave a valid association.
old, want, got, length = Ints("old want got length")
partial = And(old >= 0, want >= 0, old != want, got >= 0, got < length, length >= 4, length <= 4000000)
legacy_key = If(got == length, want, old)
witness("old short read retained stale key", And(partial, legacy_key == old, old == 0, want == 1,
        got == 1, length == 4), old, want, got, length)
after = If(got == length, want, -1)
prove("proxy-partial-read-no-hit", partial, And(after != old, after != want))

# src/view.rs, in 96-DPI logical pixels. Both icon-only and labelled rows.
w, button, inset = Ints("width84 button84 entry84")
pin_left = w - 24 - 3 * (32 + 4) - 16
toolbar_end = pin_left - 24
line = pin_left - 12
title_end = toolbar_end - 5 * (button + 4) - 8
prove("title-toolbar-separation", And(w >= 680, inset >= 0, inset <= 13,
      Or(button == 32, And(button == 72, w >= 1020))),
      And(title_end > 157 + inset, title_end < toolbar_end - 5 * button - 4 * 4,
          line - toolbar_end >= 11, pin_left - line - 1 >= 11,
          pin_left + 3 * 36 + 32 <= w))

# src/quick.rs, exclusive prefix of published frames, integer CFR positions.
count, ready, idx, remaining, payload = Ints("count ready idx remaining payload")
domain = And(count > 0, count <= 18000, ready >= 0, ready <= count, idx >= 0)
selected = If(idx < ready, idx, -1)
prove("partial-cache-no-clamp", domain, And(Or(selected == -1,
      And(selected == idx, selected < count)), If(idx >= ready, selected == -1, selected == idx)))
budget = 160 * 1024 * 1024
prove("quick-payload-budget-step", And(remaining >= 0, remaining <= budget,
      payload > 0, payload <= remaining, payload <= 4000000),
      And(remaining - payload >= 0, budget - remaining + payload <= budget))

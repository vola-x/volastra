"""A Flight Analysis's report, as the right pane shows it: what ``flight.analysis.FlightResults.to_json``
says, in the words of someone flying a model aircraft.

Cards first (the static margin with its verdict, where it trims, best
glide, slowest sink), the speeds on one bar (the stall's in red, from the
stall to best glide in green, each speed a tick labelled along it), the four charts (lift and pitch against angle, the
drag polar, sink against speed, the elevons to trim against speed),
stability as verdicts in plain words (``verdicts`` rows: Pitch,
Weathercock, Roll from sideslip, each Stable, Weak or Unstable), and the
five flight modes, each with a dot in its verdict's colour and what it is
like to fly. Never the engine's words (no Cmα, no eigenvalues): tooltips
may give the textbook symbol. ``run_section`` is the run's details, who
computed what among them.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import math
from typing import Any, Dict, List, Optional

from common import fmt

# The static margin's band (the design's): unstable at or below 0, barely
# above 5%, a good aircraft to 15%, heavy to steer past it.
MARGIN_BANDS = [(0.0, "error", "unstable, and will not fly level"),
                (0.05, "warning", "barely stable"),
                (0.15, "good", "stable"),
                (math.inf, "warning", "very stable, and heavy to steer")]
# Weathercock (yaw into the wind) and roll from sideslip, per radian:
# under these the aircraft does it, but weakly.
WEATHERCOCK_WEAK = 0.03
ROLL_WEAK = -0.02
MODE_WORDS = {
    "short period": "Short period",
    "phugoid": "Phugoid",
    "dutch roll": "Dutch roll",
    "roll": "Roll",
    "spiral": "Spiral",
}


def margin_verdict(margin: float) -> Dict[str, str]:
    for top, tone, words in MARGIN_BANDS:
        if margin <= top:
            return {"tone": tone, "words": words}
    return {"tone": "warning", "words": MARGIN_BANDS[-1][2]}


def seconds(t: float) -> str:
    if t < 1.0:
        return "%s s" % fmt(t, 1)
    if t < 10.0:
        return "%s s" % fmt(t, 2)
    return "%d s" % round(t)


def mode_words(m: dict) -> Dict[str, str]:
    """What a flight mode is like, in plain words, and how good: a nod, a
    swoop, a wag, rolling to a stop, a spiral."""
    name = m.get("name", "")
    real, imag = float(m.get("real", 0.0)), float(m.get("imag", 0.0))
    period = 2.0 * math.pi / imag if imag > 1e-9 else None
    if real < 0:
        gone = 3.0 / -real  # 95% of it gone
        if name == "roll":
            return {"tone": "good", "text": "stops rolling %s after the stick centres"
                    % seconds(1.0 / -real)}
        if name == "spiral":
            return {"tone": "good", "text": "straightens out by itself in about %s" % seconds(gone)}
        what = {"short period": "a quick nod", "phugoid": "a slow swoop",
                "dutch roll": "a wag"}.get(name, "a wobble")
        every = " every %s" % seconds(period) if period else ""
        settle = "settles in %s" if gone < 5 else "dies away in about %s"
        return {"tone": "good", "text": "%s%s, %s" % (what, every, settle % seconds(gone))}
    doubling = math.log(2.0) / real if real > 1e-12 else math.inf
    if doubling == math.inf:
        # neutral: neither dies away nor grows
        if name == "spiral":
            return {"tone": "warning", "text": "stays at the same bank angle"}
        return {"tone": "warning", "text": "does not die away"}
    if name == "spiral":
        if doubling > 10.0:
            return {"tone": "warning", "text": ("slowly tightens, doubling in %s, and is "
                                                "easy to correct")
                    % seconds(doubling)}
        return {"tone": "error", "text": "tightens quickly, doubling in %s, and is hard to fly"
                % seconds(doubling)}
    what = {"short period": "the nod", "phugoid": "the swoop", "dutch roll": "the wag",
            "roll": "the roll"}.get(name, "it")
    tone = "warning" if doubling > 5.0 else "error"
    return {"tone": tone, "text": "%s grows, doubling in %s" % (what, seconds(doubling))}


def _sink(p: dict) -> Optional[float]:
    cl, cd, v = p.get("CL") or 0.0, p.get("CD") or 0.0, p.get("speed") or 0.0
    return v * cd / cl if cl > 0 else None


def headline(results: dict) -> Optional[dict]:
    """The report's row in the tree: its static margin in its verdict's
    colour."""
    m = results.get("static_margin")
    if m is None:
        return None
    return {"text": "margin %d%%" % round(100 * m), "tone": margin_verdict(m)["tone"]}


# The static margin's scale and zones, as the Flight simulation's panel
# draws them (sims.MARGIN_ZONES): red, amber, green, amber.
MARGIN_SCALE = (-0.05, 0.25)
# The sink chart's speeds: from the stall to this many times it.
SPEED_SPAN = 2.5
# A trim with the elevons level this many times faster than the slowest
# it flies is no speed to fly at (as analysis.analyse's cruise: 4).
RUNAWAY = 4.0
MARGIN_ZONES = [(-0.05, 0.0, "error"), (0.0, 0.05, "warning"), (0.05, 0.15, "good"), (0.15, 0.25, "warning")]


def sections(results: dict, aim: Optional[str] = None, tunnel: Optional[dict] = None,
             stall_estimate: Optional[dict] = None, speed_notes: Optional[List[dict]] = None,
             run: Optional[dict] = None, weight: Optional[float] = None,
             span: Optional[dict] = None, disturb: Optional[dict] = None,
             mode_buttons: Optional[Dict[str, dict]] = None,
             speed_playhead: Optional[str] = None, geometry: Optional[dict] = None) -> List[dict]:
    """The report pane's sections. ``tunnel``: a wind tunnel sweep's
    ``TunnelFlight.to_json()`` (its stall, and its curves sampled every
    quarter degree, which the charts draw instead of the polar's points).
    ``stall_estimate``: a quick analysis's (``{"speed", "peaked"}``, as a
    tunnel's), for engines whose lift never peaks. ``speed_notes`` go
    under the speed bar (where it stalls first); ``run`` is the run's
    section (``run_section``), last; ``weight`` (kg) the weight flown,
    on the trim's card. ``span``: the lift along the span's section, after
    the speeds. Seeing how it flies: ``disturb``
    (the last disturbance's section) after the flight modes,
    ``mode_buttons`` (by the mode's name) at the modes' rows' ends (Play),
    ``speed_playhead`` the speed bar's bound motion layer (its thumb drags
    the view's scrubber). ``geometry``: the Wing Geometry's section, before Read with care. The sections a plot shows are titled as the
    plot: Balance, Speed Range."""
    out: List[dict] = []
    cards: List[dict] = []
    margin = results.get("static_margin")
    chord = (results.get("reference") or {}).get("chord") or 0.0
    curves = (tunnel or {}).get("curves") or {}
    stall_t = (tunnel or {}).get("stall") or stall_estimate or {}
    trim = results.get("cruise") or results.get("trim_neutral")
    slowest = min((p["speed"] for p in results.get("polar") or [] if p.get("speed")), default=None)
    if (trim and abs(trim.get("pitch") or 0.0) < 0.05 and slowest
            and trim.get("speed", 0.0) > RUNAWAY * slowest):
        # with the elevons level it only trims near no lift, far too fast:
        # a speed to fly at is not that (a nose-heavy CG, or no reflex)
        cards.append({"label": "Trims at", "value": "too fast",
                      "detail": "%s m/s with the elevons level. Slower flight needs up elevon."
                                % fmt(trim.get("speed", 0.0), 3)})
        trim = None
    elif trim:
        pitch = trim.get("pitch") or 0.0
        elevons = ("elevons level" if abs(pitch) < 0.05 else
                   "elevons %s° %s" % (fmt(abs(pitch), 2), "down" if pitch > 0 else "up"))
        detail = "%s° nose up · %s" % (fmt(trim.get("alpha", 0.0), 2), elevons)
        if weight:
            detail += " · %s" % ("%s kg" % fmt(weight, 2) if weight >= 1.0 else "%d g" % round(1000.0 * weight))
        cards.append({"label": "Trims at", "value": fmt(trim.get("speed", 0.0), 3), "unit": "m/s",
                      "detail": detail})
    glide = results.get("best_glide")
    if glide and glide.get("CD"):
        ratio = glide["CL"] / glide["CD"]
        cards.append({"label": "Best glide", "value": "1 : %d" % round(ratio),
                      "detail": "at %s m/s · %d m forward per metre down"
                                % (fmt(glide.get("speed", 0.0), 3), round(ratio))})
    polar = [p for p in results.get("polar") or [] if p.get("speed")]
    stall = stall_t.get("speed") or min((p["speed"] for p in polar), default=None)
    # a tunnel whose lift still rose at its last angle stalls slower still
    stall_word = "near" if not stall_t or stall_t.get("peaked") else "below"
    sink_pt = results.get("least_sink")
    sink = _sink(sink_pt) if sink_pt else None
    if sink is not None:
        detail = "at %s m/s" % fmt(sink_pt.get("speed", 0.0), 3)
        if stall:
            detail += " · stalls %s %s m/s" % (stall_word, fmt(stall, 2))
        cards.append({"label": "Slowest sink", "value": fmt(sink, 2), "unit": "m/s",
                      "detail": detail})
    first: List[dict] = []
    if margin is not None:
        v = margin_verdict(margin)
        np_behind = margin * chord * 1000.0
        words = v["words"] + (" · aiming %s" % aim if aim else "")
        first.append({
            "type": "scale", "label": "Static margin %d%%" % round(100 * margin), "verdict": words,
            "tone": v["tone"], "min": MARGIN_SCALE[0], "max": MARGIN_SCALE[1], "value": margin,
            "zones": [{"from": a, "to": b, "tone": t} for a, b, t in MARGIN_ZONES],
            "detail": ("The neutral point is %s mm %s the CG; the mean chord %s mm"
                       % (fmt(abs(np_behind), 3), "behind" if np_behind >= 0 else "ahead of",
                          fmt(chord * 1000.0, 3))) if chord else None,
            "tip": ("The static margin: how far the neutral point is behind the CG, as a "
                    "share of the mean chord")})
    if cards:
        first.append({"type": "cards", "cards": cards})
    if first:
        out.append({"title": "Balance", "controls": first})
    speeds = speed_bar(stall, sink_pt, trim, glide)
    if speeds is not None and speed_playhead:
        speeds["playhead"] = speed_playhead
        speeds["tip"] = "Drag along the bar to change the speed shown in the view. " + speeds["tip"]
    if speeds is not None:
        out.append({"title": "Speed Range", "controls": [speeds] + list(speed_notes or [])})
    if span is not None:
        out.append(span)
    # the four charts
    by_alpha = sorted(polar, key=lambda p: p.get("alpha", 0.0))
    if by_alpha:
        lift = curves.get("lift") or [[p["alpha"], p.get("CL", 0.0)] for p in by_alpha]
        moment = curves.get("moment") or [[p["alpha"], p.get("Cm", 0.0)] for p in by_alpha]
        marks = []
        if trim:
            marks.append({"x": trim.get("alpha", 0.0), "label": "trim %s°" % fmt(trim.get("alpha", 0.0), 2)})
        out.append({"title": "Lift and pitch against angle", "controls": [{
            "type": "chart", "id": "lift-pitch", "x_label": "Angle of the wing to the air, degrees",
            "series": [
                {"label": "Lift coefficient", "points": lift},
                {"label": "Pitch about the CG", "points": moment},
            ], "marks": marks}, {"type": "note", "tone": "muted",
                                 "text": ("Pitch about the CG slopes down, so the nose "
                                          "returns after a disturbance")
                                         if margin is not None and margin > 0 else
                                         ("Pitch about the CG does not slope down, so "
                                          "the nose does not return after a disturbance")}]})
        polar_pts = curves.get("drag_polar") or [[p.get("CD", 0.0), p.get("CL", 0.0)] for p in by_alpha]
        series = [{"label": "Lift against drag", "points": polar_pts}]
        if glide and glide.get("CD"):
            # the line from nothing that touches the polar: best glide
            k = 1.3
            series.append({"label": "Best glide, 1 : %d" % round(glide["CL"] / glide["CD"]),
                           "points": [[0.0, 0.0], [k * glide["CD"], k * glide["CL"]]]})
        out.append({"title": "Drag polar", "controls": [{
            "type": "chart", "id": "polar", "x_label": "Drag coefficient", "y_label": "lift",
            "series": series}]})
        sinks = curves.get("sink") or sorted(([p["speed"], _sink(p)] for p in polar if _sink(p) is not None),
                                             key=lambda q: q[0])
        # the speeds it flies at: from the stall to two and a half times
        # it (near no lift the speed and the sink run away)
        slowest = stall or min((q[0] for q in sinks), default=0.0)
        sinks = sorted((q for q in sinks if q[0] <= SPEED_SPAN * slowest), key=lambda q: q[0])
        if sinks:
            shade = []
            lo = min(q[0] for q in sinks)
            x_range = [math.floor(min(lo, slowest) - 1.0), math.ceil(max(q[0] for q in sinks))]
            if stall:
                shade.append({"from": x_range[0], "to": stall, "tone": "error",
                              "label": "stalls %s %s m/s" % (stall_word, fmt(stall, 2))})
            out.append({"title": "Sink against speed", "controls": [{
                "type": "chart", "id": "sink", "x_label": "Speed, %d to %d m/s" % tuple(x_range),
                "y_label": "m/s down", "series": [{"label": "Sink", "points": sinks}], "shade": shade,
                "x_range": x_range}]})
    curve = sorted(results.get("trim_curve") or [], key=lambda t: t.get("speed", 0.0))
    if curve:
        marks = []
        if trim and trim.get("pitch"):
            p = trim.get("pitch") or 0.0
            marks.append({"x": trim.get("speed", 0.0), "label": "trim, %s° %s"
                          % (fmt(abs(p), 2), "down" if p > 0 else "up")})
        out.append({"title": "Elevons to trim against speed", "controls": [{
            "type": "chart", "id": "trim", "x_label": "Speed, m/s", "y_label": "degrees, down +",
            "series": [{"label": "Elevons", "points": [[t["speed"], t.get("pitch", 0.0)] for t in curve]}],
            "marks": marks}]})
    rows = stability_rows(results)
    if rows:
        out.append({"title": "Stability", "controls": [{"type": "verdicts", "rows": rows}]})
    modes = results.get("modes") or []
    if modes:
        out.append({"title": "Flight Modes", "controls": mode_controls(results, mode_buttons)})
    if disturb is not None:
        out.append(disturb)
    if geometry is not None:
        out.append(geometry)
    warnings = results.get("warnings") or []
    if warnings:
        out.append({"title": "Read with care", "controls": [
            {"type": "note", "tone": "warning", "text": w} for w in warnings]})
    if run is not None:
        out.append(run)
    return out


# The speed bar's ticks: their colours (the stall red, the slowest sink the text's, the trim the accent, best glide green).
SPEED_TONES = {"Stall": "error", "Slowest sink": "info", "Trim": None, "Best glide": "good"}
SPEED_TOP = 25.0  # m/s: the bar runs to this at least, in fives past it


def speed_bar(stall: Optional[float], sink_pt: Optional[dict], trim: Optional[dict],
              glide: Optional[dict]) -> Optional[dict]:
    """The speeds on one bar from 0 to a round top speed (the ReportFlight board): under the stall red, from the stall to best
    glide green, a tick for each speed in its colour, labelled along the
    bar (the host puts crowded labels above and below)."""
    speeds = []
    if stall:
        speeds.append(("Stall", stall))
    if sink_pt and sink_pt.get("speed"):
        speeds.append(("Slowest sink", sink_pt["speed"]))
    if trim and trim.get("speed"):
        speeds.append(("Trim", trim["speed"]))
    if glide and glide.get("speed"):
        speeds.append(("Best glide", glide["speed"]))
    if not speeds:
        return None
    speeds.sort(key=lambda q: q[1])
    top = 5.0 * math.ceil(max(SPEED_TOP, 1.25 * speeds[-1][1]) / 5.0)
    zones = []
    if stall:
        zones.append({"from": 0.0, "to": stall, "tone": "error"})
        if glide and glide.get("speed", 0.0) > stall:
            zones.append({"from": stall, "to": glide["speed"], "tone": "good"})
    marks = []
    for k, v in speeds:
        m = {"at": v, "label": "%s %s" % (k, fmt(v, 3))}
        if SPEED_TONES.get(k):
            m["tone"] = SPEED_TONES[k]
        marks.append(m)
    return {"type": "scale", "min": 0.0, "max": top, "unit": "m/s", "zones": zones, "marks": marks,
            "tip": ("Red is too slow, where the aircraft stalls. Green is from the stall "
                    "to the best glide speed.")}


def stability_rows(results: dict) -> List[dict]:
    """Pitch, weathercock and roll from sideslip as verdicts (Stable, Weak,
    Unstable) with what each means; the textbook symbol in the tip."""
    margin = results.get("static_margin")
    values = ((results.get("derivatives") or {}).get("values") or {})
    rows: List[dict] = []
    if margin is not None:
        ok = margin > 0
        rows.append({"label": "Pitch", "verdict": "Stable" if ok else "Unstable", "tone": "good" if ok else "error",
                     "text": "the nose returns after a disturbance" if ok else ("the nose does not return after a "
                                                                            "disturbance"),
                     "tip": "The static margin: %d%% of the mean chord" % round(100 * margin)})
    cn_b = values.get("Cn_b")
    if cn_b is not None:
        if cn_b >= WEATHERCOCK_WEAK:
            v, tone, text = "Stable", "good", "turns into the wind"
        elif cn_b > 0:
            v, tone, text = "Weak", "warning", ("turns into the wind slowly. Larger "
                                                "winglets would help.")
        else:
            v, tone, text = "Unstable", "error", ("turns away from the wind. It needs a "
                                                  "larger fin.")
        rows.append({"label": "Weathercock", "verdict": v, "tone": tone, "text": text,
                     "tip": "Cnβ = %s per radian (at least %s turns into the wind well)"
                            % (fmt(cn_b, 2), fmt(WEATHERCOCK_WEAK, 1))})
    cl_b = values.get("Cl_b")
    if cl_b is not None:
        if cl_b <= ROLL_WEAK:
            v, tone, text = "Stable", "good", "levels its wings by itself"
        elif cl_b < 0:
            v, tone, text = "Weak", "warning", "levels its wings slowly"
        else:
            v, tone, text = "Unstable", "error", "rolls further into a slip"
        rows.append({"label": "Roll from sideslip", "verdict": v, "tone": tone, "text": text,
                     "tip": "Clβ = %s per radian" % fmt(cl_b, 2)})
    return rows


def mode_controls(results: dict, buttons: Optional[Dict[str, dict]] = None) -> List[dict]:
    """The five flight modes, each a row with a dot in its verdict's colour
    and what it is like to fly ("rough" on those the engine gives only
    roughly), then why the rough ones are, once per reason. ``buttons``:
    each mode's button at its row's end, by its name (Play)."""
    modes = results.get("modes") or []
    rough = results.get("rough_modes") or {}
    rows = []
    for m in modes:
        w = mode_words(m)
        name = MODE_WORDS.get(m.get("name"), m.get("name"))
        row = {"label": name + (" (rough)" if m.get("name") in rough else ""), "tone": w["tone"],
               "text": w["text"]}
        if buttons and m.get("name") in buttons:
            row["button"] = buttons[m["name"]]
        rows.append(row)
    controls: List[dict] = [{"type": "verdicts", "rows": rows}]
    # why the rough ones are rough, once per reason
    reasons: Dict[str, List[str]] = {}
    for m in modes:
        why = rough.get(m.get("name"))
        if why:
            reasons.setdefault(why, []).append(MODE_WORDS.get(m.get("name"), m.get("name")))
    for why, names in reasons.items():
        controls.append({"type": "note", "tone": "muted",
                         "text": "%s %s rough: %s" % (" and ".join(names), "is" if len(names) == 1 else "are", why)})
    return controls


def run_section(rows: List[dict], results: dict, notes: Optional[List[dict]] = None) -> dict:
    """The run's details: ``rows`` (values), who computed what
    (``computed_by``), and ``notes`` (what was left out)."""
    controls: List[dict] = [{"type": "values", "rows": rows}] if rows else []
    controls += [{"type": "note", "tone": "muted", "text": w} for w in results.get("computed_by") or []]
    controls += list(notes or [])
    return {"title": "The run", "controls": controls}


def summary(results: Any) -> dict:
    """What a Flight Analysis report keeps in the part's file: the results
    whole (a few KB)."""
    return {"results": results.to_json() if hasattr(results, "to_json") else dict(results)}

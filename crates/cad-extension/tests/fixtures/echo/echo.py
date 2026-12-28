"""A tiny extension for cad-extension's tests (standard library only):
answers hello and mode.*, asks the host for the part's mesh or its mass
when told to, and dies when told to crash; shows the part as the last
``mode.open`` or ``mode.part`` told it, and how many ``mode.part`` came.
Two reports with plots under them: the older
starts folded; a plot selected (or a report: its first) has its settings
and the report's sections linked to it. The action ``refuse`` is refused:
 the view answered carries why, naming
the button by default or what ``args.on`` says, and the plot's settings
keep a warning row after."""
import json
import os
import struct
import sys

LEN = struct.Struct("<I")
rfd, wfd = os.dup(0), os.dup(1)
os.dup2(2, 1)


def read_exact(n):
    out = b""
    while len(out) < n:
        chunk = os.read(rfd, n - len(out))
        if not chunk:
            sys.exit(0)  # the host is gone: stop
        out += chunk
    return out


def read_frame():
    (n,) = LEN.unpack(read_exact(4))
    header = json.loads(read_exact(n))
    blobs = [read_exact(int(m["len"])) for m in header.get("attachments", [])]
    return header, blobs


def write(header):
    body = json.dumps(header).encode()
    os.write(wfd, LEN.pack(len(body)) + body)


print("chatter before the ready line", file=sys.stderr)
os.write(wfd, b"some banner\nEXTENSION_READY 2\n")
sessions = {}
next_id = 1000


REPORTS = [("looks", "Looks", False), ("old", "Older", True)]
PLOTS = [("front", "Front"), ("side", "Side")]


def showing(sel):
    """The plot a selection shows: itself, or a report's first."""
    if "/" in sel:
        return sel
    if sel in [r for r, _, _ in REPORTS]:
        return sel + "/front"
    return None


def warning(s):
    """The settings' warning row, once something was refused."""
    if not s.get("refused"):
        return []
    return [{"type": "note", "tone": "warning", "title": "It can't", "text": "Echo refuses."}]


def view(session):
    s = sessions[session]
    sel = s.get("selected", "main")
    plot = showing(sel)
    nodes = [{"id": "main", "label": "Main"}] + [
        {"id": r, "kind": "report", "label": label, "folded": folded,
         "children": [{"id": "%s/%s" % (r, k), "kind": "plot", "label": l} for k, l in PLOTS]}
        for r, label, folded in REPORTS]
    if plot is not None:
        report = plot.split("/")[0]
        return {"title": "Echo %d" % session, "state": {"clicks": s["clicks"]},
                "tree": {"title": "Looks", "nodes": nodes}, "selected": sel,
                "settings": {"node": plot, "title": dict(PLOTS)[plot.split("/")[1]], "sections": [
                    {"switch": {"id": "edges", "label": "Edges", "value": True}, "controls": warning(s) + [
                        {"type": "range", "label": "Range", "from": {"id": "lo", "label": "From", "value": 0},
                         "to": {"id": "hi", "label": "To", "value": 1}},
                        {"type": "button", "action": "refuse", "label": "Refuse"}]}]},
                "pane": {"node": report, "title": report, "sections": [
                    {"title": l, "plot": "%s/%s" % (report, k), "shown": plot == "%s/%s" % (report, k)}
                    for k, l in PLOTS]}}
    rows = [{"label": "Triangles", "value": str(s["triangles"])}]
    rows = [{"label": "Triangles", "value": str(s["triangles"])}]
    if "mass" in s:
        rows.append({"label": "Mass", "value": json.dumps(s["mass"])})
    if "sections" in s:
        rows.append({"label": "Sections", "value": json.dumps(s["sections"])})
    rows.append({"label": "Part", "value": json.dumps(s["part"])})
    rows.append({"label": "Part changes", "value": str(s["parts"])})
    return {"title": "Echo %d" % session, "state": {"clicks": s["clicks"]},
            "tree": {"title": "Looks", "nodes": nodes},
            "selected": sel,
            "pane": {"node": "main", "title": "Main", "sections": [{"controls": [
                {"type": "values", "rows": rows}]}]}}


def ask(method, params):
    """Asks the host and waits for its answer (the header and blobs)."""
    global next_id
    write({"type": "request", "id": next_id, "method": method, "params": params})
    while True:
        reply, blobs = read_frame()
        if reply.get("id") == next_id and reply["type"] in ("response", "error"):
            break
    next_id += 1
    return reply, blobs


while True:
    header, blobs = read_frame()
    if header["type"] != "request":
        continue
    rid, method, params = header["id"], header["method"], header.get("params", {})
    if method == "extension.hello":
        write({"type": "response", "id": rid, "result": {"name": "Echo", "version": "1.0"}})
    elif method == "mode.open":
        saved = params.get("saved") or {}
        sessions[params["session"]] = {"clicks": saved.get("clicks", 0), "triangles": 0,
                                       "part": params.get("part"), "parts": 0}
        write({"type": "response", "id": rid, "result": view(params["session"])})
    elif method == "mode.select" and params.get("session") in sessions:
        sessions[params["session"]]["selected"] = params.get("node") or "main"
        write({"type": "response", "id": rid, "result": view(params["session"])})
    elif method == "mode.part" and params.get("session") in sessions:
        s = sessions[params["session"]]
        s["part"] = params.get("part")
        s["parts"] += 1
        write({"type": "response", "id": rid, "result": view(params["session"])})
    elif method == "mode.action" and params["action"] == "refuse":
        session = params["session"]
        sessions[session]["refused"] = True
        args = params.get("args") or {}
        on = args.get("on") or {"node": params.get("node"), "action": "refuse", "args": params.get("args")}
        v = view(session)
        v["refusal"] = {"title": "Can't refuse less", "reason": "Echo refuses whatever it is asked.",
                        "todo": "Ask something else.", "on": on}
        write({"type": "response", "id": rid, "result": v})
    elif method == "mode.action" and params["action"] == "crash":
        print("crashing as asked", file=sys.stderr)
        sys.stderr.flush()
        os._exit(3)
    elif method == "mode.action" and params["action"] == "mesh":
        session = params["session"]
        reply, blobs = ask("part.mesh", {"session": session, "bodies": None})
        names = [m["name"] for m in reply.get("attachments", [])]
        tri = blobs[names.index("triangles")]
        sessions[session]["triangles"] = len(tri) // 12
        write({"type": "response", "id": rid, "result": view(session)})
    elif method == "mode.action" and params["action"] == "mass":
        # the whole answer (or the error) into the view, for the test
        session = params["session"]
        reply, _ = ask("part.mass", {"session": session, "bodies": (params.get("args") or {}).get("bodies")})
        sessions[session]["mass"] = reply.get("result", reply.get("error"))
        write({"type": "response", "id": rid, "result": view(session)})
    elif method == "mode.action" and params["action"] == "sections":
        # part.sections: the answer or the error
        session = params["session"]
        args = params.get("args") or {}
        reply, _ = ask("part.sections", {"session": session, "bodies": args.get("bodies"),
                                         "span": args.get("span"), "stations": args.get("stations")})
        sessions[session]["sections"] = reply.get("result", reply.get("error"))
        write({"type": "response", "id": rid, "result": view(session)})
    elif method == "mode.action":
        session = params["session"]
        sessions[session]["clicks"] += 1
        write({"type": "event", "event": "mode.view",
               "params": {"session": session, "view": view(session)}})
        write({"type": "response", "id": rid, "result": view(session)})
    elif method == "extension.shutdown":
        write({"type": "response", "id": rid, "result": {}})
        sys.exit(0)
    else:
        write({"type": "response", "id": rid, "result": {}})

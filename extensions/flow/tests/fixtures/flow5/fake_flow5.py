"""A stand-in for flow5 (``flow5 -p -s script.xml``), for the tests:
it reads the script as flow5 does (the output folder, the project, the
plane and polar files), and answers with outputs that real flow5 7.54
wrote for the showcase's wing (the files beside this one), under the
names and folders flow5 uses, its log on stdout, status 0 whatever
happens, as flow5.

FAKE_FLOW5_SLEEP=<s>: wait that long first (a cancel test).
FAKE_FLOW5_FAIL=1: log an error and write nothing, as flow5 does when a
polar is refused.
FAKE_FLOW5_LOSE_LOG=<n>: the first n stability runs in a folder lose the
end of their log from "Calculating eigenthings" on, as flow5 can; counted in ``<case folder>.fake_lost`` beside the
case's folder (which app writes anew each run).
"""

import io
import os
import shutil
import sys
import time
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))


def text(root, path, default=""):
    """flow5 reads its tags without regard to case."""
    node = root
    for name in path.split("/"):
        found = None
        for child in node:
            if child.tag.lower() == name.lower():
                found = child
                break
        if found is None:
            return default
        node = found
    return (node.text or "").strip()


def main(argv):
    # flow5 writes UTF-8 (alpha, degrees) whatever the locale
    sys.stdout = io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8", line_buffering=True)
    if "-s" not in argv:
        print("usage: flow5 -s <script>")
        return 0
    script = argv[argv.index("-s") + 1]
    print("Reading script " + script, flush=True)
    root = ET.parse(script).getroot()
    out_dir = text(root, "Metadata/Directories/output_dir")
    project = text(root, "Metadata/project_file_name") or "script"
    plane_dir = text(root, "Metadata/Directories/plane_definition_xml_dir")
    plane_file = text(root, "Plane_Analysis/Plane_Definition_Files/Plane_File_Name")
    polar_file = text(root, "Plane_Analysis/Plane_Analysis_Files/Analysis_File_Name")
    plane = ET.parse(os.path.join(plane_dir, plane_file)).getroot()
    polar = ET.parse(os.path.join(plane_dir, polar_file)).getroot()
    plane_name = text(plane, "Plane/Name")
    polar_name = text(polar, "Polar/Polar_Name")
    kind = text(polar, "Polar/Type")
    with open(os.path.join(os.path.dirname(script), "fake_flow5_argv.txt"), "w") as f:
        f.write("\n".join(argv) + "\n")
    wait = float(os.environ.get("FAKE_FLOW5_SLEEP", "0") or 0)
    if wait:
        print("Solving the problem... ", flush=True)
        time.sleep(wait)
    print("Script imported, no parsing error")
    print("   added the plane: %s from file %s" % (plane_name, plane_file))
    if os.environ.get("FAKE_FLOW5_FAIL") == "1":
        print("Checking plane and polar data")
        print("   error: reference area is 0m²")
        print("Panel analysis completed ... Errors encountered")
        return 0
    base = os.path.join(out_dir, project, plane_name)
    opps = os.path.join(base, polar_name)
    os.makedirs(opps, exist_ok=True)
    if kind == "FIXEDSPEEDPOLAR":
        shutil.copy(os.path.join(HERE, "fixed", "polar.csv"), os.path.join(base, polar_name + ".csv"))
        shutil.copy(os.path.join(HERE, "fixed", "opp-4.csv"), os.path.join(opps, " 4_00°_12_00m_s.csv"))
    elif kind == "FIXEDLIFTPOLAR":
        shutil.copy(os.path.join(HERE, "level", "polar.csv"), os.path.join(base, polar_name + ".csv"))
    elif kind == "STABILITYPOLAR":
        shutil.copy(os.path.join(HERE, "stability", "polar.csv"), os.path.join(base, polar_name + ".csv"))
        shutil.copy(os.path.join(HERE, "stability", "opp.csv"), os.path.join(opps, "ctrl=0- 8_80°_12_08m_s.csv"))
        with open(os.path.join(HERE, "stability", "log.txt"), encoding="utf-8") as f:
            log = f.read()
        counter = os.path.dirname(os.path.abspath(script)) + ".fake_lost"
        lost = int(open(counter).read()) if os.path.exists(counter) else 0
        if lost < int(os.environ.get("FAKE_FLOW5_LOSE_LOG", "0") or 0):
            log = log[: log.index("          Calculating eigenthings")]
            with open(counter, "w") as f:
                f.write(str(lost + 1))
        sys.stdout.write(log)
    print("Panel analysis completed successfully")
    print("_____Plane analyses completed_____", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

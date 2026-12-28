"""Trim a real case's outputs into small test fixtures, same formats.

    python3 make_fixtures.py <a finished study's case folder> cube-case

``cube-case`` was made from a Coarse run of the 100 mm cube (air, 20 m/s,
+x, free air) that stopped at iteration 303: the tables keep their first
40 rows, the pressure its first 400 samples, three slices the polygons
just behind the cube, the streamlines 3 of the 60 lines.
"""
import os, sys, struct, glob, shutil

PACKAGE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
src = sys.argv[1]; dst = sys.argv[2]
if os.path.exists(dst): shutil.rmtree(dst)
def trim_dat(rel, n):
    s = os.path.join(src, rel); d = os.path.join(dst, rel)
    os.makedirs(os.path.dirname(d), exist_ok=True)
    out = []; rows = 0
    for line in open(s):
        if line.startswith('#'): out.append(line); continue
        if rows < n: out.append(line); rows += 1
    open(d, 'w').write(''.join(out))
trim_dat('postProcessing/coefficients/0/coefficient.dat', 40)
trim_dat('postProcessing/residuals/0/solverInfo.dat', 40)
trim_dat('postProcessing/force_body0/0/force.dat', 40)
t = os.path.basename(glob.glob(os.path.join(src, 'postProcessing/partPressure/*'))[0])
trim_dat('postProcessing/partPressure/%s/p_part.raw' % t, 400)

def parse(path):
    d = open(path, 'rb').read()
    return d
def be(fmt, vals): return struct.pack('>%d%s' % (len(vals), fmt), *vals)

def read_vtk(path):
    sys.path.insert(0, PACKAGE)
    from flow.results import read_vtk
    return read_vtk(path)

def write_vtk(path, title, pts, cells, cellkey, u, timevalue=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'wb') as f:
        f.write(b'# vtk DataFile Version 2.0\n' + title + b'\nBINARY\nDATASET POLYDATA\n')
        if timevalue is not None:
            f.write(b'FIELD FieldData 1\nTimeValue 1 1 float\n' + be('f', [timevalue]) + b'\n\n')
        else:
            f.write(b'\n')
        f.write(b'POINTS %d float\n' % (len(pts)//3) + be('f', pts) + b'\n')
        flat = []
        for c in cells: flat.append(len(c)); flat.extend(c)
        f.write(b'%s %d %d\n' % (cellkey, len(cells), len(flat)) + be('i', flat) + b'\n')
        f.write(b'POINT_DATA %d\nFIELD FieldData 1\nU 3 %d float\n' % (len(pts)//3, len(pts)//3) + be('f', u) + b'\n')

def subset(v, cells):
    used = sorted({i for c in cells for i in c}); remap = {o: n for n, o in enumerate(used)}
    pts = []; u = []
    U = v.point_data['U'][1]
    for o in used:
        pts.extend(v.points[3*o:3*o+3]); u.extend(U[3*o:3*o+3])
    return pts, [[remap[i] for i in c] for c in cells], u

for k in (0, 5, 10):
    sl = glob.glob(os.path.join(src, 'postProcessing/slices/*/slice%d.vtk' % k))[0]
    v = read_vtk(sl)
    # keep the polygons whose first point is just behind the part
    keep = [c for c in v.polygons if 0.05 < v.points[3*c[0]] < 0.09 and -0.02 < v.points[3*c[0]+2] < 0.02]
    pts, cells, u = subset(v, keep)
    write_vtk(os.path.join(dst, 'postProcessing/slices/%s/slice%d.vtk' % (t, k)), b"time='%s'" % t.encode(), pts, cells, b'POLYGONS', u, float(t))
tr = glob.glob(os.path.join(src, 'postProcessing/sets/streamLines/*/track0.vtk'))[0]
v = read_vtk(tr)
lines = [v.lines[i] for i in (0, 25, 59)]
pts, cells, u = subset(v, lines)
write_vtk(os.path.join(dst, 'postProcessing/sets/streamLines/%s/track0.vtk' % t), b'track0', pts, cells, b'LINES', u)
print('fixtures in', dst)

# Gotchas in Open CASCADE

What it does that you would not expect, and what to do about it. Everything else is in
`crates/gotchas.md`, with when to add an entry.

## Fillets and chamfers

- **A fillet always follows tangent edges.** `BRepFilletAPI_MakeFillet` runs along every edge that meets the picked one tangentially, and nothing stops it.
- **A fillet or chamfer writes tolerances into the body it is given**, whether it builds or not, so Undo returns to another body. We build on a copy of the topology (`untouched` in `ops.cpp`). When one build gives two answers in a session, look first for an input OCCT changed.
- **A valid, tangent fillet can still be wrong.** Ask also whether an edge picked is still sharp, whether the volume moved the right way, and whether it holds at radii between the round ones.
- **OCCT's round is a circle square to the edge, not a rolling ball's**: up to 1% of the round's volume apart on a saddle, and neither is wrong.
- **OCCT takes faces within 5.7° of each other for tangent** and runs one round through such corners. We use a hundredth of a radian, and OCCT's own angle where that builds nothing (patches 0020, 0024).
- **A fillet on an acute edge reaches r·cot(α/2) from it**, not a few radii. When a check refuses a sound result, look at what the check assumes.
- **A solid made of sewn faces can pass `isValid` and still fillet inside out.** Unify its faces (`ShapeUpgrade_UnifySameDomain`) first; `ShapeFix` does not help.
- **A round's seam can lie on its line of contact**, its curve a whole turn outside the face, and the checker refuses a good shape. Turn the face's frame half a turn.

## Booleans

- **OCCT never crosses one argument's shapes with each other**, and gives a wrong answer without a word: two crossing lines swept as one tool cut a box in two, not four. Every shape that may meet another is an argument of its own; copies that overlap are fused first.
- **A boolean can lose a body, or return the part uncut, and the checker passes it**, where bodies only graze or a side passes a pole by a hair. `sound.cpp` holds each result to what went in: whatever calls OCCT's booleans goes through it.
- **Two freeform faces that lie on each other, or meet only in an edge, can be intersected for ever.** Build every boolean of freeform bodies with `over_skins`.
- **Two faces that share an edge may cross again a hair from it.** A vertex on both, away from the edges they share, says so.
- **Every volume can add up while a sliver is on the wrong side of a cut.** Weigh each piece, not the sum.
- **A fuzzy value is on every edge the boolean leaves**, and can turn seconds into minutes. Put a tolerance on the one vertex known loosely instead.
- **Leave faces that touch along a curve out of the intersections**: OCCT is weakest there. Their shared edges still split them.
- **A sphere against a freeform face loses pieces where the curve ends on the seam near a pole** (patch 0001), and the checker passes the open shell. Count the edges on one face only.
- **`ShapeUpgrade_UnifySameDomain` can break a valid fuse**: faces of one cylinder with frames of opposite hands stay apart, yet their edges are merged. Check the refined shape.
- **A cut that takes the whole body returns Ok** with an empty shape.
- **A sheet that does not cut a solid through still changes it**: one solid of two shells, the sheet inside it. One piece means not cut, so keep the body as it was.
- **Edges given to `BRepAlgoAPI_Splitter` split faces and never the solid.**
- **The order OCCT lists pieces in follows their size.** Never number them by it: a longer region swaps two bodies' names. `pieces.rs` tells them apart.
- **Two equal shapes are not one shape**: a boolean goes another way where its arguments share a face.
- **`Modified` of a shell or a compound argument of the general fuse is empty**, and one result said twice in a `BRepTools_History` reads as a split.
- **An edge can lie where it should and run at another pace on its face than in space**, and the checker refuses it. `mend_paces` mends it.
- **The general fuse brings curves on a closed surface into one turn and leaves the face's bounds as they were**, so an area comes out negative. Turn the surface so its seam is far away.

## Offsets, shells and drafts

- **An offset past a curve's centre does not fail: it turns inside out**, valid and facing the other way. So does a shell whose walls are thicker than a round. Look at both where a face went and the way it faces.
- **A thick solid whose walls all but fill the body is invalid and says done.**
- **An offset refuses a surface with a C0 knot anywhere on it**, not only on the face, and takes a knot of full multiplicity for a crease though the surface is smooth. Ask `surfaces::offsettable` first.
- **An offset joins two faces by crossing their whole surfaces**, carried on far past the faces. Where a crease fades that stops short, and the faces come back whole, unjoined and "valid".
- **Offsets of freeform faces can turn on the last digit of a placement.** A pass after a round trip through a file is luck, not a fix.
- **`BRepOffsetAPI_MakeOffset` finds no plane in one straight line, crashes on two open wires together, and takes outward for inward on a circle whose plane faces back.** One wire at a time, and compare the areas.
- **`BRepOffsetAPI_MakeOffset` splits a freeform edge's offset** wherever the profile's medial axis branches.
- **`BRepOffsetAPI_DraftAngle` ignores angles under 1e-4 rad and says done**, crashes on a cone's side about its base, and makes a valid solid of nonsense where faces meet. Check the volume.
- **`BRepAlgoAPI_Defeaturing` takes solids only**, and gives the shape back unchanged when the faces round a gap cannot meet.
- **Slicing by two sheets that meet tangentially runs for minutes.** Sew them into one first.

## Extrudes, sweeps, lofts and fills

- **Prisms, revolves, lofts, pipes and `BRepFill::Face` write curves into the edges they are given**, so a profile kept between builds grows slower at every build. Give them a private copy.
- **A prism of NaN geometry returns Ok, and one up to a NaN point never returns.** NaN passes `l <= 1e-6`: check `is_finite`.
- **A revolve of 360° and a hair makes a sliver of the hair**, and `BRepPrimAPI_MakeRevol::Generated` is empty for an edge square to the axis on a whole turn.
- **A profile that touches its axis needs the axis moved onto its points**, not the points onto the axis.
- **A loft's section and a sweep's take the outer wire alone.** Holes are swept apart and cut away.
- **A loft of closed profiles is closed but not periodic**: no face of it can cross its seam. Make a periodic copy first.
- **The corrected Frenet frame comes back turned round a closed curve that is not flat** (patch 0039), and a flat path whose ends point exactly opposite ways does not sweep. Give a flat path its normal as a fixed binormal.
- **When a sweep twists on simple curves, its profile and path are the wrong way round.**
- **`BRepOffsetAPI_MakeFilling` crashes on an edge that is a copy** and shares nothing with the face beside it. `BRepFill_Filling` takes `GeomAbs_C1` for curvature and refuses `GeomAbs_G2`.
- **`GeomLib::ExtendSurfByLength` changed the surface it was given**, which every copy of the body shares (patch 0100).
- **A plane's or a cylinder's frame has a hand.** A mirror image's faces are left-handed: described by place, z and x alone, one comes back with its normal reversed.

## Curves, faces and seams

- **A result must not depend on where a seam is.** Turn the cut round the axis and compare each result with the first: it finds more faults than any one failure does.
- **A seam, and the vertex where a closed edge closes, are nothing the user drew.** A rim a seam crosses is several edges where the view shows one: read picks through `surface::with_rims`.
- **A size in a surface's parameters is not a size in millimetres**: 1e-4 rad is 10 mm on a 100 m arc. Several OCCT faults were this one. `UResolution` and `VResolution` convert.
- **A curve on a closed surface cannot be projected onto it at the seam**, where a point has two places. Write it from where its points were made.
- **An arc's parameters run past 2π** (330° to 390°) and a point's parameter on it does not. Compare directions.
- **A trim longer than a curve's period folds into it, and equal bounds mean the whole period.**
- **`IsPeriodic` of a trimmed curve is its basis curve's.** `IsClosed` asks the ends.
- **A face can have an edge of no length** (a sphere's pole), with no curve in space. Drop it from a loop.
- **An edge can run over part of its curve.** Converted to a spline it keeps the whole: cut it to the edge.
- **`GeomConvert_ApproxCurve` approximates a conic.** `GeomConvert::CurveToBSplineCurve` is exact and rational.
- **`Geom_BSplineSurface` cannot be cut or extended past its bounds, but it can be evaluated there.**
- **An edge's own direction means nothing**: OCCT gives an intersection whichever it likes. The way a face's boundary runs along it lasts.
- **The ends of a projected arc or spline need not be numbered as drawn.** A relation by them can name the other end.
- **Fillets, knits and imports leave circles and planes stored as B-splines.** Looking for a shape by its type misses them: `cad_core::fit` finds what they are.
- **`ShapeAnalysis_FreeBounds::ConnectEdgesToWires` and `ShapeFix` change the edges they are given**, which are the body's. Give them a copy.
- **Sewing drops a face that meets none of the others**, so a closed result does not prove that every face went in.
- **A compound counts two equal sub-shapes once.** Two copies of one part at one placement shift every later index: copy each before placing it.
- **`TopoDS_Builder::Add` moves the child by the parent's inverse location** and reverses it under a reversed parent. Add to a bare parent.
- **`TopoDS_Shape::Moved` makes the location a chain one longer each time.** After 600 moves everything that reads the shape is slow.
- **`BRepBuilderAPI_GTransform` makes every face a B-spline**, flat ones too.
- **Reading a shape back must not work its numbers out again**: a direction made unit once more moves its last digits. `binary_check` compares the bytes.

## Measuring

- **`BRepGProp` takes at most 61 points across a face, whatever its spans**: a lofted wing was a quarter off. `props.cpp` integrates span by span. What builds read still takes OCCT's numbers, as saved parts would move.
- **An open shell answers a volume**, a number that means nothing. A solid turned inside out has a negative one.
- **`BRepGProp` of a compound of solids apart can have its centre wrong.** Measure solid by solid and add.
- **The volume of a small cut is not the difference of two large ones**: half a percent apart between equal copies.
- **The faces of a sewn solid do not quite close.** Whether it is closed is told by its edges, never by integrating.
- **A meshed shape's bounding box is its mesh's**, short of a curved face by the deflection, `AddOptimal`'s too. Pass `useTriangulation = false`. An unmeshed spline face's box is its poles', up to ten times too big.
- **`BRepExtrema` can answer 0 for two bodies well apart**, and is slow to say "not within". Ask `boundariesWithin`, never the distance and a comparison.
- **`BRepClass3d_SolidClassifier` can call a point on a face IN.** Ask either side of the point.
- **Integration leaves noise in a symmetric part's products of inertia.** Read under 1e-5 of the largest as nothing.

## Meshing

- **A mesh can be wrong where the solid is right**, every corner on its face. The middles of the triangles, or their area against the wires', show it.
- **The mesher can lay triangles over one another and report no fault.** We measure each plane's triangles against its area and mesh it again with Delabella.
- **A face whose wire touches itself or another at a vertex is valid and gets no triangles** (`meshTouching`).
- **The mesh of a freeform face depends on where the shape stands**: moved, a third of its triangles can change. Planes, cylinders, cones and tori keep theirs.
- **A mesh's own `Deflection()` is not its distance from the face.** It compares points of equal parameters.
- **A stopped mesher commits a half made face and sets no status.** Keep nothing while a stop is asked.
- **An offset of a face with a crease in it meshes for half a minute.** A mesh that blows up is the surface's fault, not the mesher's.
- **Two meshers' faces close only where they take the same points**, to the last bit of an f32.
- **An edge with no curve in space is drawn from its curve on a surface, which may be millimetres off** after a stretch.

## Hidden lines and sections

- **HLR decides a whole edge by one point** where it crosses none of a face's edges. `put_right` in `hlr.cpp` asks again.
- **HLR draws edges and outlines alone.** The line where two bodies meet is an edge of neither: `meet.cpp` finds it.
- **`HLRBRep::MakeEdge` draws what it has no kind for as fifteen points joined up**, however big it is.
- **A ring made of one face, its seam on its outline, loses one side.** `seam_aside` projects it turned.
- **What a view shows must not depend on how many threads hid it.** `CAD_HLR_THREADS` of 1, 2, 3, 5 and 8 give the same bytes. The same is not yet right: `view_judge` tells by rays.
- **A ray that hits a face proves the face is there. One that finds nothing may have missed.**
- **`HLRBRep_Curve` has two parameters, its own and its projection's**, alike but for a straight edge at a slant to the view. It also needs `Update` after `Curve`.
- **`Contap` keeps a surface's bounds in file statics**: two outline searches at once overwrite each other's.
- **An outline can be lost in the standard views and drawn in an isometric.** Look at every view, and run `Contap_Contour` on the face alone.
- **An outline walk can go round a small loop thousands of times.** Look at the points of each walked line before you cut anything.
- **An exception in the hider is swallowed**, and the edge is drawn as seen.
- **A cylinder's seam comes as a sharp edge, hidden edges repeat under seen ones, and a circle seen edge-on is a straight spline.**
- **A section on a plane lying on a face does not close**, and a section of several overlapping solids at once has wrong faces. Cut each solid apart.
- **A section of freeform faces is a polyline of thousands of points** unless its approximation is set before it builds.
- **`BRepOffsetAPI_NormalProjection` throws, or gives nothing, for a freeform edge seen end-on.** Project its control points.

## STEP

- **OCCT names what the file leaves unnamed after its kind** ("SOLID", "COMPOUND"), or after its entity id, which changes with every export.
- **Some programs name each solid and not its product, or every product "0" and only the instances.** Look by instance, then by product. A name several products share names nothing.
- **An imported body's element numbers mean nothing in the next export**: another order, other splits, ends 1e-7 mm away.
- **XCAF gives two bodies of one geometry one product**, named by the last. Add a copy.
- **A torus whose major radius is under its minor is written as a surface of revolution**, so a round trip is not exact.
- **Styled items come in another order from run to run.**

## Speed, threads and stopping

- **OCCT stops only where it asks its progress range**, and a fillet, `ThruSections` and `MakePipeShell` never ask. Run such a call apart (`apart::stoppable`) on a shape of its own: it goes on writing into what it was given.
- **OCCT's own code catches an exception thrown to stop it** and takes it for a failed piece. A stop returns "not done".
- **Leaving `main` while OCCT works on a thread crashes.** The engine leaves with `_exit`.
- **`InParallel` meshing waits for its slowest thread at every stage**: twice as slow on a busy computer.
- **Whether threads pay in a boolean goes by how hard its intersections are**, not by its number of faces.
- **Bodies turned off the axes intersect for nothing in their boxes.** `SetUseOBB` took a pattern's fuse from 7 ms to 0.8.
- **An adaptor, a classifier or a `BRepExtrema_DistShapeShape` made for each query walks every edge of the face.** C++ makes the adaptor silently where a face is passed for one.
- **`BRepCheck_Analyzer` grows with the square of a face's edges.**
- **`GCPnts_AbscissaPoint` measures the whole curve for each point asked.** `Along` in `fills.cpp` keeps the lengths.
- **An evaluator of a spline surface keeps one span**, so points taken here and there build it again each time.
- **`BRepTopAdaptor_FClass2d` changes itself while it answers.** It needs a lock.
- **OCCT keeps state between operations in one process**, and its maps go by address: compare with two runs of the same build before you call a difference yours.

## Working on OCCT

- **Work on OCCT in a clone of its own** (`CAD_OCCT_SRC`, `occt/README.md`): `make occt` replaces the libraries of every checkout.
- **A class whose size changed needs every library and `cad-occt` built again.** One library swapped under an older engine crashes it, or makes it ten times slower.
- **A new patch makes every drawing project again as it opens**, unless it is shown to change no view and named in `PROJECTS_ALIKE`. Any change to `hlr.cpp` does so too, a comment included.
- **A patch's own test must be built (`CAD_OCCT_TESTS=1`) and find something**: two empty answers agree. CMake does not watch `FILES.cmake`: run it again after adding a test.
- **A bound that skips work must be held to brute force**, on real views and on made-up ones, never to a picture that looks the same.
- **A compiler that inlines more changes last digits**, and so what a freeform part builds to.

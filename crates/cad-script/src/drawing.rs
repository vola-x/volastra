//! What can be asked of a drawing: its sheets, views, dimensions, notes and
//! tables ([`crate::actions::ALL`] holds these too).

use crate::actions::{Action, Of, may, need};

/// The headings these are listed under.
pub(crate) const GROUPS: &[(&str, &[&str])] = &[
    (
        "Drawings",
        &["drawing.", "template.", "model.", "sheet.", "view."],
    ),
    (
        "Dimensions, notes and tables on drawings",
        &[
            "dimension.",
            "note.",
            "mark.",
            "annotation.",
            "balloon.",
            "table.",
            "style.",
        ],
    ),
];

/// Two lists of actions as one.
pub(crate) const fn joined<const N: usize>(a: &[Action], b: &[Action]) -> [Action; N] {
    let mut out = [a[0]; N];
    let mut i = 0;
    while i < N {
        out[i] = if i < a.len() { a[i] } else { b[i - a.len()] };
        i += 1;
    }
    out
}

pub(crate) const ACTIONS: &[Action] = &[
    Action::new("template.list", Of::App, "The sheet templates a drawing can use")
        .answers("[{template, name, what, standard, papers, problems}]"),
    Action::new("drawing.set", Of::Drawing, "Change a drawing's own settings")
        .changes()
        .more("Units bring their usual decimals; what is measured stays as it is. A variable is used in any text of the drawing as {{name}}.")
        .args(&[
            may("standard", "iso|ansi", "the drafting standard"),
            may("projection", "first|third", "the projection angle"),
            may("units", "mm|cm|m|in|ft", "what lengths are written in"),
            may("decimals", "number", "of lengths, 0 to 6"),
            may("angle_decimals", "number", "of angles, 0 to 4"),
            may("linear_text", "text", "what a linear dimension says, {{dim}} its value"),
            may("angle_text", "text", "what an angle says"),
            may("radius_text", "text", "what a radius says"),
            may("diameter_text", "text", "what a diameter says"),
            may("variables", "{name: text}", "made or changed; null takes one away"),
        ])
        .answers("{standard, projection, units, decimals, angle_decimals, linear_text, angle_text, radius_text, diameter_text, variables}"),
    Action::new("drawing.names", Of::Drawing, "What {{names}} a drawing's text can use, and what they come to")
        .more("Title block fields, notes and dimensions' texts take them: the model's properties and variables, the sheet's, the view's, the date. A view's are those of text on it.")
        .args(&[
            may("sheet", "name or id", "on which (the first)"),
            may("view", "name or id", "on a view"),
        ])
        .answers("[{name, value, of, what}]"),
    Action::new("model.add", Of::Drawing, "Add a part or an assembly a drawing draws")
        .changes()
        .more("A drawing draws as many as it needs: an assembly and the parts it is made of.")
        .args(&[need("of", "name or number", "an open part or assembly")])
        .answers("{model, id, kind, doc, views}"),
    Action::new("model.change", Of::Drawing, "Change what a drawing says of a model")
        .changes()
        .more("Title blocks and notes read its properties as {{name}}: one set here wins over the part's own, in this drawing alone.")
        .args(&[
            may("model", "name or id", "which (the only one)"),
            may("properties", "{name: text}", "part_number, description, material and any other; null: the part's own"),
            may("configuration", "name", "which of the part's all its views show; null: its default"),
        ])
        .answers("{model, id, kind, doc, configuration, properties, views}"),
    Action::new("model.locate", Of::Drawing, "Say where the file of a model not found is")
        .changes()
        .args(&[
            may("model", "name or id", "which (the only one)"),
            need("path", "path", "the file"),
        ])
        .answers("the models"),
    Action::new("sheet.make", Of::Drawing, "Add a sheet")
        .changes()
        .more("Like the last one where not said otherwise.")
        .args(&[
            may("name", "text", "what to call it"),
            may("paper", "A4|A3|A2|A1|A0|ANSI A to ANSI E|custom", "its size"),
            may("orientation", "landscape|portrait", "which way up"),
            may("custom", "[w, h]", "the size of custom paper, mm"),
            may("scale", "1:2", "its views' where they have none of their own"),
            may("template", "name", "its sheet template (template.list), or none"),
            may("fields", "{field: text}", "its title block's"),
            may("hidden", "true|false", "not drawn or exported"),
            may("locked", "true|false", "what is on it cannot be moved"),
            may("after", "name or id", "the sheet it goes after (the last)"),
        ])
        .answers("as sheet.get"),
    Action::new("sheet.change", Of::Drawing, "Change a sheet")
        .changes()
        .more("Give only what changes. A field's value may use {{names}} (drawing.names); an empty one falls back to the template's. Views keep their middles as the scale changes.")
        .args(&[
            may("sheet", "name or id", "which (the first)"),
            may("name", "text", "what to call it"),
            may("paper", "A4|A3|A2|A1|A0|ANSI A to ANSI E|custom", "its size"),
            may("orientation", "landscape|portrait", "which way up"),
            may("custom", "[w, h]", "the size of custom paper, mm"),
            may("scale", "1:2", "its views' where they have none of their own"),
            may("template", "name", "its sheet template (template.list), or none"),
            may("fields", "{field: text}", "its title block's"),
            may("hidden", "true|false", "not drawn or exported"),
            may("locked", "true|false", "what is on it cannot be moved"),
            may("at", "[x, y]", "where its top-left corner goes on the canvas, mm; a sheet never put anywhere sits beside the others"),
            may("number", "1 to the count", "which numbered sheet it is in exports and {{sheet_number}}; the canvas stays as it is"),
        ])
        .answers("as sheet.get"),
    Action::new("sheet.copy", Of::Drawing, "Copy a sheet and all that is on it")
        .changes()
        .more("As Copy and Paste: the copy goes after the last sheet, its views of the same models, what is on them measured anew. Views made from another view (projected, section, detail) stay behind for now, as Copy leaves them.")
        .args(&[
            need("sheet", "name or id", "which"),
            may("name", "text", "what to call the copy"),
        ])
        .answers("as sheet.get"),
    Action::new("sheet.move", Of::Drawing, "Move a sheet among the sheets")
        .changes()
        .more("Sheets called SheetN take the number of their place.")
        .args(&[
            need("sheet", "name or id", "which"),
            may("after", "name or id", "the one it goes after (the start)"),
        ])
        .answers("the sheets, in order"),
    Action::new("sheet.delete", Of::Drawing, "Delete sheets and what is on them")
        .changes()
        .more("Never the last. Sheets called SheetN take the number of their place.")
        .args(&[need("sheets", "names", "which")])
        .answers("the sheets left"),
    Action::new("sheet.get", Of::Drawing, "A sheet, whole: what is on it and where")
        .more("Places on a sheet are mm from its top left corner, down. `room` is inside the border and clear of the title block.")
        .args(&[may("sheet", "name or id", "which (the first)")])
        .answers("{sheet, id, paper, size, scale, template, room, fields, views, annotations}"),
    Action::new("sheet.picture", Of::Drawing, "A picture of a sheet, as a PNG file")
        .more("As it prints. Look at it to check what you made; area or view looks closer.")
        .args(&[
            may("sheet", "name or id", "which (the first)"),
            may("area", "[x0, y0, x1, y1]", "only that of it, mm from its top left"),
            may("view", "name or id", "only round a view"),
            may("size", "number", "pixels along its longer side, 64 to 8192 (2000)"),
            may("monochrome", "true", "all of it black"),
            may("path", "path", "where to write it (a temporary file)"),
            may("replace", "true", "write over a file that is there"),
        ])
        .answers("{path, sheet, size}"),
    Action::new("view.make", Of::Drawing, "Place a view on a sheet")
        .changes()
        .more("standard3 is the front, top and side views on an empty sheet, at a scale that fits. projected, section and detail are made from another view; a section is put on the side it is looked at from, and cuts right through where cut is, or through a point. `at` is the middle of the view; without it, it goes beside the one it is made from, or in the middle of the sheet. One in line with its parent stays in line.")
        .args(&[
            need("kind", "front|back|top|bottom|left|right|isometric|standard3|projected|section|detail|flat", "what it shows"),
            may("of", "name or id", "which model (the only one)"),
            may("from", "name or id", "the view one projected, cut or enlarged is made from"),
            may("sheet", "name or id", "on which (its parent's, or the first)"),
            may("at", "[x, y]", "where its middle goes on the sheet, mm from the top left"),
            may("direction", "right|left|up|down|up_right|up_left|down_right|down_left", "where a projected view or a section goes from its parent, and so what it shows"),
            may("cut", "[[x, y], [x, y]]", "a section's line, in the view it cuts: mm of the model from its origin, y up"),
            may("through", "[x, y] or element", "a point a section's line goes through, in place of cut"),
            may("along", "x|y|[x, y]", "which way that line runs"),
            may("flip", "true", "a section looks the other way than its place says"),
            may("centre", "[x, y] or element", "the middle of what a detail enlarges, in its parent"),
            may("radius", "number", "how much round it, mm of the model"),
            may("body", "name", "the sheet metal body a flat pattern lays flat (the only one)"),
            may("name", "text", "what to call it"),
            may("scale", "sheet|parent|1:2", "its own scale; a detail's is twice its parent's"),
            may("hidden_lines", "visible|removed|wireframe", "lines behind others"),
            may("tangent", "visible|thin|removed", "where faces run smoothly into each other"),
            may("label", "true|false", "its name and scale under it"),
            may("letter", "text", "a section's or detail's"),
            may("configuration", "name", "which of the model's it shows"),
            may("aligned", "true|false", "kept in line with its parent"),
            may("turn", "degrees", "turned on the sheet, counter-clockwise; what is in it turns with it"),
            may("hide", "names", "components of an assembly it leaves out"),
            may("only", "names", "the only components it shows"),
            may("leave_whole", "names", "components a section does not cut: shafts, bolts"),
            may("ghosts", "true|false", "those left out drawn faint on screen; a sheet's picture and an export leave them out"),
            may("hatch", "name", "a section's hatch style (style.list)"),
            may("hatches", "{component: style}", "components' own hatch styles"),
            may("line_style", "name", "of its lines"),
            may("hidden", "true|false", "not drawn or exported"),
            may("locked", "true|false", "it cannot be moved by hand"),
        ])
        .answers("as view.get; standard3: {views}"),
    Action::new("view.change", Of::Drawing, "Change a view, or several")
        .changes()
        .more("Give only what changes. Components are named as in doc.tree of the assembly (Pin<1>).")
        .args(&[
            need("views", "names or ids", "which"),
            may("name", "text", "what to call it"),
            may("scale", "sheet|parent|1:2", "the sheet's, its parent's or its own"),
            may("hidden_lines", "visible|removed|wireframe", "lines behind others"),
            may("tangent", "visible|thin|removed", "where faces run smoothly into each other"),
            may("orientation", "front|back|top|bottom|left|right|isometric", "the side it looks from"),
            may("label", "true|false", "its name and scale under it"),
            may("label_by", "[x, y]", "its label moved from its own place; [0, 0] puts it back"),
            may("letter", "text", "a section's or detail's"),
            may("configuration", "name", "which of the model's it shows; null: the drawing's"),
            may("aligned", "true|false", "kept in line with its parent"),
            may("turn", "degrees", "turned on the sheet, counter-clockwise; what is in it turns with it"),
            may("flip", "true|false", "a section looks the other way than the side of its cut it is on says (true), or as it says (false); view.get says which"),
            may("cut", "[[x, y], [x, y]]", "a section's line, in the view it cuts"),
            may("centre", "[x, y] or element", "a detail's, in its parent"),
            may("radius", "number", "a detail's, mm of the model"),
            may("body", "name", "a flat pattern's sheet metal body"),
            may("hide", "names", "components it leaves out"),
            may("show", "names or all", "components it shows again"),
            may("only", "names", "the only components it shows"),
            may("ghosts", "true|false", "those left out drawn faint on screen; a sheet's picture and an export leave them out"),
            may("leave_whole", "names", "components a section does not cut"),
            may("cut_again", "names", "those it does"),
            may("hatch", "name", "a section's hatch style (style.list); null: the standard's"),
            may("hatches", "{component: style}", "components' own hatch styles; null: the view's"),
            may("line_style", "name", "of its lines; null: the standard's"),
            may("edge_styles", "{element: name}", "line styles of single edges; null: the view's"),
            may("hidden", "true|false", "not drawn or exported"),
            may("locked", "true|false", "it cannot be moved by hand"),
        ])
        .answers("as view.get"),
    Action::new("view.move", Of::Drawing, "Move a view on its sheet, or to another")
        .changes()
        .more("Views in line with it keep in line, as they do by hand.")
        .args(&[
            need("view", "name or id", "which"),
            may("at", "[x, y]", "where its middle goes, mm from the top left"),
            may("by", "[x, y]", "or how far it moves"),
            may("sheet", "name or id", "the sheet it goes to"),
        ])
        .answers("as view.get"),
    Action::new("view.copy", Of::Drawing, "Copy views and what is on them")
        .changes()
        .args(&[
            need("views", "names or ids", "which"),
            need("at", "[x, y]", "where the middle of the copy goes"),
            may("sheet", "name or id", "on which (its own)"),
        ])
        .answers("as view.get"),
    Action::new("view.delete", Of::Drawing, "Delete views, what is on them and what is made from them")
        .changes()
        .args(&[need("views", "names or ids", "which")])
        .answers("{deleted}"),
    Action::new("view.get", Of::Drawing, "A view, whole")
        .more("`at` is the middle of what it draws and `box` round it, on the sheet. x, y and toward say which way its right, its top and its viewer are in the model.")
        .args(&[need("view", "name or id", "which")])
        .answers("{view, id, sheet, kind, of, at, box, scale, x, y, toward, origin, hidden_lines, tangent, label}"),
    Action::new("view.elements", Of::Drawing, "The edges and corners a view shows, to dimension and point at")
        .more("Edge12 is element.list's Edge12 of the part; in an assembly's view, Pin<1>:Edge12. Their numbers change as the model does: what is on one follows it. from, to, centre and position are in the view, mm of the model from its origin (view.get), y up; `at` is on the sheet. A line with edge_on is a circle or an arc seen edge-on: its ends are where it turns, and Edge12.start, .end, .left, .right, .top, .bottom and .centre are its points there.")
        .args(&[
            need("view", "name or id", "in which"),
            may("kind", "edge|vertex|outline|bend", "outline: the edge of a curved face as seen; bend: a flat pattern's"),
            may("form", "line|circle|arc|ellipse|curve|point", "what it looks like there"),
            may("component", "name", "only of this one, in an assembly"),
            may("along", "x|y|[x, y]", "only lines that way in the view"),
            may("x", "number", "only all of it at this x in the view"),
            may("y", "number", "only all of it at this y"),
            may("radius", "number", "only this one"),
            may("length", "number", "only this one"),
            may("near", "[x, y]", "the nearest to a place on the sheet first"),
            may("within", "[x0, y0, x1, y1]", "only all of it within, on the sheet"),
            may("hidden", "true", "those not drawn too"),
            may("largest", "count", "the longest"),
            may("smallest", "count", "the shortest"),
            may("first", "count", "only so many"),
        ])
        .answers("{view, elements: [{element, form, from, to, centre, radius, position, length, at, hidden}], more}"),
    Action::new("view.components", Of::Drawing, "What a view of an assembly draws of each component")
        .args(&[need("view", "name or id", "which")])
        .answers("[{component, hidden, box, cut, hatch}]: without box, nothing of it shows"),
    Action::new("dimension.make", Of::Drawing, "Dimension what a view shows")
        .changes()
        .more("on is one element or two, named as view.elements names them: Edge12 (an edge's length, a circle's diameter, an arc's radius), Edge12.centre, Edge12.top, Vertex3. Two edges, corners or centres: the distance between them; two edges at an angle: the angle. Without at it goes outside the view, clear of the rest. It follows the model; values and text read in the drawing's units. Not on an assembly's lines yet: add the part as a model and dimension a view of it.")
        .args(&[
            need("view", "name or id", "in which"),
            need("on", "element, or two", "what it measures"),
            may("kind", "horizontal|vertical|aligned|radius|diameter|angle", "what it measures (as the elements and its place say)"),
            may("reflex", "true", "an angle's outside"),
            may("at", "[x, y]", "where its text goes on the sheet"),
            may("side", "top|bottom|left|right", "of the view, where no at is given"),
            may("text", "text", "its whole text, {{dim}} its value; null: the drawing's"),
            may("before", "text", "before its value: 4× "),
            may("after", "text", "after its value: THRU"),
            may("tolerance", "0.1|+0.1/-0.05|none", "± or + and −, in its units"),
            may("override", "number", "what it says in place of what is measured; null: the model's"),
            may("decimals", "0 to 6", "null: its style's"),
            may("text_align", "parallel|perpendicular|horizontal", "which way its text reads"),
            may("text_place", "inline|offset", "in the line, or clear of it"),
            may("arrows", "in|out", "inside or outside the extension lines"),
            may("far_side", "true", "a radius's or diameter's leader on the far side"),
            may("style", "name", "its dimension style (style.list)"),
            may("name", "text", "what the drawing's tree calls it"),
        ])
        .answers("as annotation.get: {id, kind, view, text, value, at, box, on, measure, tolerance, ...}"),
    Action::new("dimension.change", Of::Drawing, "Change dimensions")
        .changes()
        .more("Give only what changes. annotation.move moves them.")
        .args(&[
            need("dimensions", "ids", "which"),
            may("kind", "horizontal|vertical|aligned|radius|diameter", "what a length or round one measures"),
            may("reflex", "true|false", "an angle's outside"),
            may("text", "text", "its whole text, {{dim}} its value; null: the drawing's"),
            may("before", "text", "before its value"),
            may("after", "text", "after its value"),
            may("tolerance", "0.1|+0.1/-0.05|none", "± or + and −, in its units"),
            may("override", "number", "what it says in place of what is measured; null: the model's"),
            may("decimals", "0 to 6", "null: its style's"),
            may("text_align", "parallel|perpendicular|horizontal", "which way its text reads"),
            may("text_place", "inline|offset", "in the line, or clear of it"),
            may("arrows", "in|out", "inside or outside the extension lines"),
            may("far_side", "true|false", "a radius's or diameter's leader"),
            may("style", "name", "its dimension style; null: the drawing's"),
        ])
        .answers("as annotation.get"),
    Action::new("note.make", Of::Drawing, "Put a note on a sheet, with leaders or without")
        .changes()
        .more("In a view it moves with the view and its leaders point at the view's elements, following them; on the sheet it points at places. Text may use {{names}} (drawing.names). A leader to an assembly's line is a dot that does not follow.")
        .args(&[
            need("text", "text", "what it says; \\n starts a line"),
            may("view", "name or id", "the view it is in"),
            may("sheet", "name or id", "or the sheet it is on (the first)"),
            may("on_sheet", "true", "on the view's sheet, not in it"),
            may("to", "elements or [x, y]s", "what its leaders point at"),
            may("at", "[x, y]", "its top left corner on the sheet (beside what it points at)"),
            may("border", "true|false", "a box round it"),
            may("align", "left|centre|right", "its lines"),
            may("height", "number", "its text's cap height, mm (its style's)"),
            may("corner", "auto|top_left|top_right|bottom_left|bottom_right", "where its leaders meet it"),
            may("style", "name", "its font style (style.list)"),
            may("hide_leaders", "true|false", "kept but not drawn"),
            may("name", "text", "what the drawing's tree calls it"),
        ])
        .answers("as annotation.get"),
    Action::new("note.change", Of::Drawing, "Change notes")
        .changes()
        .more("Give only what changes; to replaces its leaders ([] none).")
        .args(&[
            need("notes", "ids", "which"),
            may("text", "text", "what it says"),
            may("to", "elements or [x, y]s", "what its leaders point at"),
            may("border", "true|false", "a box round it"),
            may("align", "left|centre|right", "its lines"),
            may("height", "number", "cap height, mm; null: its style's"),
            may("corner", "auto|top_left|top_right|bottom_left|bottom_right", "where its leaders meet it"),
            may("style", "name", "its font style; null: the drawing's"),
            may("hide_leaders", "true|false", "kept but not drawn"),
        ])
        .answers("as annotation.get"),
    Action::new("mark.make", Of::Drawing, "Centre marks, a centreline or an intersection point in a view")
        .changes()
        .more("Centre marks: on every circle and arc named, or found ({\"find\": {\"form\": \"circle\"}} marks them all). A centreline: between two circles' centres, or two edges. An intersection: where two straight edges would meet, a point to dimension to by its id. Each follows the model.")
        .args(&[
            need("kind", "centre_mark|centreline|intersection", "which"),
            need("view", "name or id", "in which"),
            need("on", "elements", "what it marks"),
        ])
        .answers("as annotation.get, or a list"),
    Action::new("annotation.list", Of::Drawing, "The dimensions, notes, marks, balloons and tables on a drawing")
        .args(&[
            may("sheet", "name or id", "only on this sheet"),
            may("view", "name or id", "only in this view"),
            may("kind", "dimension|linear|radius|diameter|angle|note|centre_mark|centreline|intersection|balloon|bom|bend_table|revision_table|revision_cloud|revision_mark|geometric_tolerance|datum|weld|surface_finish", "only these"),
            may("lost", "true", "only those that lost what they were on"),
        ])
        .answers("[{id, kind, name, view or sheet, text, value, at, box, lost}]"),
    Action::new("annotation.get", Of::Drawing, "An annotation, whole")
        .more("`at` is a dimension's or balloon's middle, a note's or table's top left corner, on the sheet. One that lost what it was on says what it was and what in its view it could be now (annotation.attach).")
        .args(&[need("annotation", "id", "which")])
        .answers("{id, kind, ..., on, lost: [{which, was, could_be}]}"),
    Action::new("annotation.move", Of::Drawing, "Move annotations on the sheet")
        .changes()
        .more("A dimension's text moves, its lines follow; a balloon's circle moves, its leader stays on its component. Marks stay on what they mark.")
        .args(&[
            need("annotations", "ids", "which"),
            may("at", "[x, y]", "where one goes (as annotation.get's at)"),
            may("by", "[x, y]", "or how far they move"),
        ])
        .answers("as annotation.get"),
    Action::new("annotation.change", Of::Drawing, "Rename, hide, lock or restyle annotations")
        .changes()
        .args(&[
            need("annotations", "ids", "which"),
            may("name", "text", "what the drawing's tree calls it; empty: what it is"),
            may("hidden", "true|false", "not drawn or exported"),
            may("locked", "true|false", "it cannot be moved by hand"),
            may("line_style", "name", "a mark's line style; null: the standard's"),
            may("on_sheet", "true|false", "a note's or table's: on its sheet, or in the view under it"),
        ])
        .answers("as annotation.get"),
    Action::new("annotation.attach", Of::Drawing, "Put what an annotation lost back on the model")
        .changes()
        .more("After a change to the model took away what it was on: annotation.get says what it was and what it could be now.")
        .args(&[
            need("annotation", "id", "which"),
            need("to", "element", "what it is on now, in its view"),
            may("which", "1|2", "which of what it is on (the first lost)"),
        ])
        .answers("as annotation.get"),
    Action::new("annotation.delete", Of::Drawing, "Delete annotations")
        .changes()
        .args(&[need("annotations", "ids", "which")])
        .answers("{deleted}"),
    Action::new("table.make", Of::Drawing, "Put a bill of materials or a bend table on a sheet")
        .changes()
        .more("A bill of materials lists an assembly's parts, a row a part, numbered as its first component went in; its part numbers and descriptions are the parts' own properties until table.change sets them here. A bend table lists a flat pattern view's bends, and the view tags them. annotation.move moves it, annotation.delete takes it away.")
        .args(&[
            need("kind", "bom|bend", "which"),
            may("of", "name", "the assembly a bill of materials lists (the drawing's only one)"),
            may("sheet", "name or id", "on which (the first)"),
            may("view", "name or id", "the flat pattern view a bend table lists"),
            may("at", "[x, y]", "its top left corner (a BOM: the sheet's top right corner; a bend table: under its view)"),
        ])
        .answers("as table.get"),
    Action::new("table.get", Of::Drawing, "A table's rows")
        .args(&[need("table", "id", "which")])
        .answers("{id, kind, of, columns, rows_per_column, rows: [{item, part_number, description, qty, material, mass, part, components}]}"),
    Action::new("table.change", Of::Drawing, "Fill in a bill of materials' cells, or choose its columns")
        .changes()
        .more("Null, or the part's own text, gives a cell back to the part. The item numbers and quantities are the assembly's.")
        .args(&[
            need("table", "id", "which"),
            may("rows", "{item or part: {part_number, description}}", "what its cells say"),
            may("columns", "[material, mass]", "the columns it has besides its four; mass is of one"),
            may("rows_per_column", "number or null", "how many rows are under each other before it goes on beside itself (all)"),
        ])
        .answers("as table.get"),
    Action::new("balloon.make", Of::Drawing, "Number components of an assembly's view with balloons")
        .changes()
        .more("Each says its part's item number in the bill of materials. Its leader goes to the component's longest edge in the view, or the element named; without at, balloons go round the view, clear of the rest.")
        .args(&[
            need("view", "name or id", "in which"),
            need("on", "components", "Pin<1>, several, or an element of one: Pin<1>:Edge3"),
            may("at", "[x, y]", "where one's circle goes on the sheet"),
        ])
        .answers("as annotation.get, or a list"),
    Action::new("style.list", Of::Drawing, "The drawing's line, hatch, font and dimension styles")
        .more("What a style sets itself; what it does not set it takes from based_on, or the standard's. comes_to is it with those filled in.")
        .args(&[may("kind", "line|hatch|font|dimension", "only these")])
        .answers("[{style, kind, based_on, folder, standard, default, ..., comes_to}]"),
    Action::new("style.make", Of::Drawing, "Make a style")
        .changes()
        .args(&[
            need("kind", "line|hatch|font|dimension", "which"),
            may("name", "text", "what to call it (Line style 2)"),
            may("based_on", "name", "the style it takes what it does not set from"),
            may("copy_of", "name", "or a style it starts as a copy of"),
            may("settings", "{setting: value}", "as style.change"),
        ])
        .answers("as style.list"),
    Action::new("style.change", Of::Drawing, "Change a style; what uses it follows")
        .changes()
        .more("Line: width, line_type (continuous|dashed|chain|double_chain|dotted), dash_scale, colour (#rrggbb), layer, no_export. Hatch: pattern (lines|cross|solid|none), angle, spacing, line, alternate_angle, material. Font: height, width_factor, case (as_typed|upper), embed. Dimension: text_height, arrow (filled|open|tick|dot), arrow_length, arrow_width, gap, overshoot, precision, trim_zeros, line. Lengths are mm of paper; null takes what it inherits.")
        .args(&[
            need("style", "name", "which"),
            may("kind", "line|hatch|font|dimension", "where several kinds have the name"),
            may("settings", "{setting: value}", "what changes"),
            may("name", "text", "a new name; what uses it follows"),
            may("default", "true", "the dimension style new dimensions take"),
        ])
        .answers("as style.list"),
    Action::new("style.delete", Of::Drawing, "Delete a style; what used it takes the standard's")
        .changes()
        .args(&[
            need("style", "name", "which"),
            may("kind", "line|hatch|font|dimension", "where several kinds have the name"),
        ])
        .answers("{deleted}"),
    Action::new("drawing.export", Of::Drawing, "Write a drawing's sheets as PDF, SVG or DXF")
        .more("As Export writes them, once its views are drawn: a PDF of all the sheets, a DXF of all of them side by side, an SVG a sheet (more than one: a file each, called after the sheet). A view the engine could not draw is left out, and said.")
        .args(&[
            need("path", "path", "the file: .pdf, .svg or .dxf"),
            may("format", "pdf|svg|dxf", "as the file's name ends, where this is not given"),
            may("sheets", "names", "which (all those not hidden)"),
            may("monochrome", "true|false", "all of it black (true)"),
            may("outlines", "true", "text as outlines, not fonts"),
            may("weights", "true|false", "lines as thick as their styles say (true)"),
            may("replace", "true", "write over files that are there"),
        ])
        .answers("{files, sheets, left_out}"),
    Action::new("drawing.check", Of::Drawing, "What is wrong with a drawing")
        .more("Views not drawn or out of date, models not open, what lost what it was on, text whose {{names}} came to nothing, views and text off the sheet or over the title block, views or text on top of each other, and title block cells left empty. Look at a sheet.picture too: this cannot see everything.")
        .answers("{ok, problems: [{kind, says, sheet, view, annotation}]}"),
];

#[cfg(test)]
mod tests {
    /// Ghosts are drawn on screen only, never on paper (`layout.rs`), and
    /// the help says so where they are asked for.
    #[test]
    fn ghosts_are_said_to_be_on_screen_only() {
        for id in ["view.make", "view.change"] {
            let action = crate::actions::find(id).expect(id);
            let ghosts = action.args.iter().find(|a| a.name == "ghosts").expect(id);
            assert!(ghosts.what.contains("on screen"), "{id}: {}", ghosts.what);
            assert!(ghosts.what.contains("export"), "{id}: {}", ghosts.what);
        }
    }
}

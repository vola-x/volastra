### Text of crates/cad-engine/src/interface.rs: a part's sketches, planes, axes, points and surfaces
### offered to other parts, and its copies of other parts'.

# an edit of a copy of another part's item, refused. $label: the copy; $part: the part it is from
engine-interface-label-is-from-part = Unable to edit { $label }. Edit it in { $part }, or break the link.
# interface.offer or interface.use on an assembly or an algorithmic part
engine-interface-only-a-part-has-an-interface = Only a part has an interface
# interface.offer on anything else, a face or a feature
engine-interface-only-these-can-be-added = Only sketches, planes, axes, points and surfaces can be added to the interface
# interface.use in a part in Free mode
engine-interface-not-in-free-mode = Unable to use another part's interface in Free mode
# interface.use of the part's own item
engine-interface-already-this-parts-own = This item already belongs to this part
# interface.use with curves that do not match, or a surface that cannot be read
engine-interface-that-item-is-damaged = That item could not be used. Its data is damaged.
# interface.break on the part's own object
engine-interface-that-is-not-from-another-part = That item does not come from another part

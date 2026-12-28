# Editing a part in its assembly

Work on a part with the rest of the assembly drawn around it.

Select a component and choose **Edit in Context**. The part opens in its own tab, and the
other components show around it but cannot be selected. **Show Assembly** turns them off.
**Return to Assembly** goes back.

## Interfaces

An interface is what one part offers to others, such as a bolt pattern or a mounting face,
so that both stay matched.

1. In the first part, select a sketch, plane, axis, point or surface and choose **Add to
   Interface**.
2. Edit the second part in context. **Show Interfaces** draws what the other parts offer.
3. Select what you need and choose **Use in This Part**.

The second part keeps its own copy. When the first part changes, or moves in the assembly,
the **Interface** panel says so. Choose **Update** to follow it. Nothing changes until you
do.

Two parts cannot use each other, directly or through other parts: each change to one would
put the other out of date again. An item you cannot use is grey, and its tooltip says which
part is in the way. Offer what both need from a third part instead. Imbrex refuses a commit
that would do it too, where two people each made half. If two parts already use each other,
neither copy can be updated until you choose **Break Link** in one of them.

**Update Moved References…** updates every part in the assembly at once. **Break Link**
turns a copy into the part's own geometry.

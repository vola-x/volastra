# Variables and configurations

## Variables

A variable is a named value that many dimensions can use. Add one in the **Variables**
panel, then type its name into any value field. Expressions such as `width / 2 + 5` work
too. Typing `=` lists every variable.

Change the variable and everything that uses it follows. A field that follows a variable
cannot be changed by accident. Right-click it to show the variable or to unlink it.

Each variable shows its name and its value. Double-click it to type a new value.
Right-click it to rename it, delete it or add a description, which shows under its name.
Point at it to see what uses it.

Parts and assemblies both have variables.

## Configurations

Configurations are versions of one part or assembly in one file, such as three lengths of
the same bracket.

1. Press + in the **Configurations** panel and name the new one. It starts as a copy of
   the one showing.
2. Right-click a variable, or a value in a feature's panel, and choose **Vary by
   Configuration**. The Configuration Table opens. If there is only one configuration, a
   second is made for you.
3. Type each configuration's value in the table.

A small icon beside a variable's name marks one that varies. **Same in Every
Configuration**, in its right-click menu, gives it one value again. **Show Configuration
Table**, in the Configurations panel, opens the table at any time.

These can differ between configurations:

- values of variables
- which features, components and mates are suppressed
- a body's material
- properties, such as the part number
- in an assembly, which configuration of each part is used

Click a configuration to show it. The one with the star is the default, used wherever no
other is chosen. **Rebuild All Configurations** builds any that are out of date.

Assemblies and drawings choose which configuration of a part they show. Click the label on
its row.

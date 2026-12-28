### Text of crates/cad-core/src/interface.rs: parts whose interfaces would use each other's.

# an item of another part, not used: that part already uses this one. $part: the other part
core-interface-uses-this-part = Unable to use this item while { $part } uses this part. Both can use a third part instead.
# the same, where it does so through other parts. $through: those, a list
core-interface-uses-this-part-through = Unable to use this item while { $part } uses this part through { $through }. Both can use a third part instead.
# a copy of another part's item, not updated: each part uses the other. $part: the other part
core-interface-use-each-other = Unable to update while this part and { $part } use each other. Choose Break Link in one of them.
# the same, where the other part uses this one through other parts. $through: those, a list
core-interface-use-each-other-through = Unable to update while this part and { $part } use each other through { $through }. Choose Break Link in one of them.

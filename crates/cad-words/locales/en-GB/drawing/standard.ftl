### Text of crates/cad-drawing/src/standard.rs: a paper's name and which way up it is.

# in Paper::name: a paper of a size of its own, as a list of papers shows it
drawing-standard-custom = Custom
# in Orientation::word: which way up a sheet is, alone. $way: landscape or portrait, the message's choice
drawing-standard-way = { $way ->
    [landscape] landscape
   *[portrait] portrait
}
# A paper and which way up it is: "A3 landscape". $paper: the paper's name; $way: landscape or portrait, the message's choice
drawing-standard-paper-way = { $paper } { $way ->
    [landscape] landscape
   *[portrait] portrait
}

### Text of crates/cad-engine/src/bodies.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in mass_or_none, passed to refuse
engine-bodies-a-mass-is-a-number-of = a mass must be more than 0 kg
# in mass_or_none, passed to refuse
engine-bodies-a-centre-is-x-y-z = a centre must be [x, y, z] in mm, each a number or null
# in set_bodies, passed to refuse
engine-bodies-only-a-material-goes-on-the = Only a material can be applied to the part
# in set_bodies, passed to RpcError
engine-bodies-that-body-is-no-longer-in = That body is no longer in the part

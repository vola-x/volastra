### Text of crates/cad-occt/cpp/sweeps.cpp, moved unchanged:
### the bridge throws a failure in the user's words by its id (said.h),
### which cad_occt::surfaces::said reads. Each message's comment names the
### C++ function it is in.

# in guidedProfile
occt-sweeps-a-loft-with-guide-curves-takes = A loft with guide curves needs each profile to be one region without holes, or one chain of curves

# in through
occt-sweeps-a-lofts-profiles-are-all-closed = A loft's profiles must be all closed or all open

# in through
occt-sweeps-these-profiles-do-not-loft = These profiles could not be lofted

# in guideWire
occt-sweeps-guide-is-gone = Guide { $guide } no longer exists

# in guideWire
occt-sweeps-guide-is-curves-that-do-not = The curves of guide { $guide } are not joined end to end. Use one curve for each guide.

# in through (features read $guide and $profile back: surface.rs)
occt-sweeps-guide-does-not-touch-profile = Guide { $guide } does not touch profile { $profile }. Use Pierce to join them.

# Flow

Air or water flowing round a part, in a virtual wind tunnel on your own computer. It also
studies how an aircraft would fly. Flow reads the part and never changes it.

Flow is an extension, and an early one: check anything important another way.

## What it needs

Python 3, and [OpenFOAM](https://www.openfoam.com) for the wind tunnel. Flight Analysis uses
flow5 and AVL. If one is missing, Flow says so and tells you how to install it. If it is
installed somewhere unusual, set the place in **Settings › Flow**.

## Running a wind tunnel

1. Open a part and choose **Flow** on the Evaluate tab.
2. Select the simulation. Choose which side the air comes from, air or water, and which
   bodies are in it.
3. Select **Wind Tunnel**. Set the speed, and how fine the mesh is. Finer takes longer.
4. Press **Run**. You can carry on working while it runs.

The report gives drag, lift, and how much each body adds. In the view it can show pressure
on the part, streamlines you can drag about, a slice of the air's speed, and the forces.

Reports are kept with the part, so you can compare one with the next after a change.

## Studying flight

**New Flight Simulation** is for aircraft. Say which way the nose points and what each body
is: wing, control surface, fin or body.

- It shows the balance at once: whether the aircraft is stable, and where its centre of
  gravity should be.
- Its **Wind Tunnel** tests a range of angles and finds the best glide, the slowest sink and
  the stall.
- **Flight Analysis** is quicker. It estimates the same, and how the aircraft behaves after
  it is disturbed, which you can play in the view.

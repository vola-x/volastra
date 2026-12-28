//! The shared kernel scenarios against the mock kernel.

mod common;

use cad_kernel::mock::MockKernel;

#[test]
fn mock_sketch_session() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(common::sketch_session(&mock.client));
}

#[test]
fn mock_sketch_states() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(common::sketch_states(&mock.client));
}

#[test]
fn mock_sketch_editing() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(common::sketch_editing(&mock.client));
}

#[test]
fn mock_detached_solve() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(common::detached_solve(&mock.client));
}

#[test]
fn mock_sketch_curves() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(common::sketch_curves(&mock.client));
}

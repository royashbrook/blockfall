#[test]
fn blood_staticlib_is_callable_from_rust() {
    let mut out = [0u32; 1];
    assert_eq!(bfmesh_harness::blood::probe(&[1, 2, 40], &mut out), 44);
    assert_eq!(out[0], 43);
}

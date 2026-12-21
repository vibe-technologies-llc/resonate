use std::cmp::Ordering;

#[cfg(target_os = "android")]
type Compared = unsafe extern "C" fn(
    *const std::ffi::c_void,
    *const std::ffi::c_void,
    *mut std::ffi::c_void,
) -> std::ffi::c_int;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
unsafe extern "C" fn qsort_r(
    base: *mut std::ffi::c_void,
    count: usize,
    width: usize,
    compared: Compared,
    context: *mut std::ffi::c_void,
) {
    if count < 2 || width == 0 {
        return;
    }

    let bytes = base.cast::<u8>();
    let order = ordered(count, |left, right| {
        let answer = unsafe {
            compared(
                bytes.add(left * width).cast(),
                bytes.add(right * width).cast(),
                context,
            )
        };

        answer.cmp(&0)
    });
    let whole = unsafe { std::slice::from_raw_parts_mut(bytes, count * width) };

    laid_in(whole, width, &order);
}

fn ordered(count: usize, mut compared: impl FnMut(usize, usize) -> Ordering) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();

    order.sort_by(|&left, &right| compared(left, right));
    order
}

fn laid_in(whole: &mut [u8], width: usize, order: &[usize]) {
    let sorted: Vec<u8> = order
        .iter()
        .flat_map(|&at| whole[at * width..][..width].iter().copied())
        .collect();

    whole.copy_from_slice(&sorted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_laid_in_the_order_their_comparison_gives_and_ties_keep_their_places() {
        let mut whole = *b"c1a2b3a4";

        let keys = whole;
        let width = 2;

        let order = ordered(whole.len() / width, |left, right| {
            keys[left * width]
                .cmp(&keys[right * width])
                .then(left.cmp(&right))
        });

        laid_in(&mut whole, width, &order);

        assert_eq!(order, [1, 3, 2, 0]);
        assert_eq!(&whole, b"a2a4b3c1");
    }
}

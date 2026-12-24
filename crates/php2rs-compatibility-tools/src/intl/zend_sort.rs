//! PHP's `zend_sort()`: the hybrid insertion sort and quicksort that
//! `zend_hash_sort()` runs, so `Collator::asort()` leaves values the
//! collator calls equal in the order PHP leaves them.
//!
//! Ported from php-src's `Zend/zend_sort.c` at the `php-8.4.27` tag, the
//! PHP version of this repository's oracle. This module is the one
//! exception to the repository's no-PHP-source rule (AGENTS.md, README.md).
//!
//! Upstream: php-src `Zend/zend_sort.c` (PHP 8.4.27)
//!
//! Licence of the code this module is ported from:
//!
//! ```text
//! +----------------------------------------------------------------------+
//! | Zend Engine                                                          |
//! +----------------------------------------------------------------------+
//! | Copyright (c) Zend Technologies Ltd. (http://www.zend.com)           |
//! +----------------------------------------------------------------------+
//! | This source file is subject to version 2.00 of the Zend license,     |
//! | that is bundled with this package in the file LICENSE, and is        |
//! | available through the world-wide-web at the following url:           |
//! | http://www.zend.com/license/2_00.txt.                                |
//! | If you did not receive a copy of the Zend license and are unable to  |
//! | obtain it through the world-wide-web, please send a note to          |
//! | license@zend.com so we can mail you a copy immediately.              |
//! +----------------------------------------------------------------------+
//! | Authors: Xinchen Hui <laruence@php.net>                              |
//! |          Sterling Hughes <sterling@php.net>                          |
//! +----------------------------------------------------------------------+
//! ```
//!
//! The Zend Engine License 2.00 is in `LICENSE-Zend` next to this file.
//!
//! `zend_sort()` itself is, in php-src's words, "Derived from LLVM's libc++
//! implementation of `std::sort`", which is dual licensed under the
//! University of Illinois/NCSA Open Source License and the MIT license:
//!
//! ```text
//! Copyright (c) 2009-2012 by the contributors listed at
//! http://llvm.org/svn/llvm-project/libcxx/trunk/CREDITS.TXT
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to
//! deal in the Software without restriction, including without limitation the
//! rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
//! sell copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in
//! all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
//! FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
//! IN THE SOFTWARE.
//! ```
//!
//! The C code works on byte pointers into an array of buckets; here the
//! same steps run on indexes into a slice, and `swp()` is
//! [`slice::swap`] (`zend_hash_bucket_swap()` moves a whole bucket, key
//! and value).

use std::cmp::Ordering;

/// The slice and the comparison: `cmp(a, b) > 0` is
/// `gt(a, b)`.
struct Sorter<'a, T, F> {
    v: &'a mut [T],
    cmp: F,
}

impl<T, F: FnMut(&T, &T) -> Ordering> Sorter<'_, T, F> {
    fn gt(&mut self, a: usize, b: usize) -> bool {
        (self.cmp)(&self.v[a], &self.v[b]) == Ordering::Greater
    }

    const fn swp(&mut self, a: usize, b: usize) {
        self.v.swap(a, b);
    }

    /// `zend_sort_2()`.
    fn sort2(&mut self, a: usize, b: usize) {
        if self.gt(a, b) {
            self.swp(a, b);
        }
    }

    /// `zend_sort_3()`.
    fn sort3(&mut self, a: usize, b: usize, c: usize) {
        if !self.gt(a, b) {
            if !self.gt(b, c) {
                return;
            }
            self.swp(b, c);
            if self.gt(a, b) {
                self.swp(a, b);
            }
            return;
        }
        if !self.gt(c, b) {
            self.swp(a, c);
            return;
        }
        self.swp(a, b);
        if self.gt(b, c) {
            self.swp(b, c);
        }
    }

    /// `zend_sort_4()`.
    fn sort4(&mut self, a: usize, b: usize, c: usize, d: usize) {
        self.sort3(a, b, c);
        if self.gt(c, d) {
            self.swp(c, d);
            if self.gt(b, c) {
                self.swp(b, c);
                if self.gt(a, b) {
                    self.swp(a, b);
                }
            }
        }
    }

    /// `zend_sort_5()`.
    #[expect(clippy::many_single_char_names, reason = "zend_sort_5()'s names")]
    fn sort5(&mut self, a: usize, b: usize, c: usize, d: usize, e: usize) {
        self.sort4(a, b, c, d);
        if self.gt(d, e) {
            self.swp(d, e);
            if self.gt(c, d) {
                self.swp(c, d);
                if self.gt(b, c) {
                    self.swp(b, c);
                    if self.gt(a, b) {
                        self.swp(a, b);
                    }
                }
            }
        }
    }

    /// Moves the value at `i` down to `j`, shifting the ones between up.
    const fn rotate(&mut self, j: usize, i: usize) {
        let mut k = i;
        while k > j {
            self.swp(k, k - 1);
            k -= 1;
        }
    }

    /// `zend_insert_sort()` of the `nmemb` values from `start`.
    fn insert_sort(&mut self, start: usize, nmemb: usize) {
        match nmemb {
            0 | 1 => {}
            2 => self.sort2(start, start + 1),
            3 => self.sort3(start, start + 1, start + 2),
            4 => self.sort4(start, start + 1, start + 2, start + 3),
            5 => self.sort5(start, start + 1, start + 2, start + 3, start + 4),
            _ => {
                let end = start + nmemb;
                let sentry = start + 6;
                for i in start + 1..sentry {
                    let mut j = i - 1;
                    if !self.gt(j, i) {
                        continue;
                    }
                    while j != start {
                        j -= 1;
                        if !self.gt(j, i) {
                            j += 1;
                            break;
                        }
                    }
                    self.rotate(j, i);
                }
                for i in sentry..end {
                    let mut j = i - 1;
                    if !self.gt(j, i) {
                        continue;
                    }
                    loop {
                        j -= 2;
                        if !self.gt(j, i) {
                            j += 1;
                            if !self.gt(j, i) {
                                j += 1;
                            }
                            break;
                        }
                        if j == start {
                            break;
                        }
                        if j == start + 1 {
                            j -= 1;
                            if self.gt(i, j) {
                                j += 1;
                            }
                            break;
                        }
                    }
                    self.rotate(j, i);
                }
            }
        }
    }

    /// `zend_sort()` of the `nmemb` values from `base`.
    fn sort(&mut self, mut base: usize, mut nmemb: usize) {
        loop {
            if nmemb <= 16 {
                self.insert_sort(base, nmemb);
                return;
            }
            let start = base;
            let end = start + nmemb;
            let offset = nmemb >> 1;
            let pivot = start + offset;
            if nmemb >> 10 != 0 {
                let delta = offset >> 1;
                self.sort5(start, start + delta, pivot, pivot + delta, end - 1);
            } else {
                self.sort3(start, pivot, end - 1);
            }
            self.swp(start + 1, pivot);
            let pivot = start + 1;
            let mut i = pivot + 1;
            let mut j = end - 1;
            'partition: loop {
                while self.gt(pivot, i) {
                    i += 1;
                    if i == j {
                        break 'partition;
                    }
                }
                j -= 1;
                if j == i {
                    break 'partition;
                }
                while self.gt(j, pivot) {
                    j -= 1;
                    if j == i {
                        break 'partition;
                    }
                }
                self.swp(i, j);
                i += 1;
                if i == j {
                    break 'partition;
                }
            }
            self.swp(pivot, i - 1);
            if (i - 1) - start < end - i {
                self.sort(start, (i - start) - 1);
                base = i;
                nmemb = end - i;
            } else {
                self.sort(i, end - i);
                nmemb = (i - start) - 1;
            }
        }
    }
}

/// `zend_sort()`: sorts `v` by `cmp` exactly as PHP does, which is not
/// stable: values `cmp` calls equal end in the order PHP's algorithm
/// leaves them.
pub fn zend_sort<T>(v: &mut [T], cmp: impl FnMut(&T, &T) -> Ordering) {
    let len = v.len();
    Sorter { v, cmp }.sort(0, len);
}

#[cfg(test)]
mod tests {
    use super::zend_sort;

    #[test]
    fn sorts_like_any_sort() {
        for len in [0, 1, 2, 3, 4, 5, 6, 7, 16, 17, 100, 1023, 1024, 3000] {
            let mut seed: u64 = 7;
            let mut v: Vec<u64> = (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    seed >> 40
                })
                .collect();
            let mut expected = v.clone();
            expected.sort_unstable();
            zend_sort(&mut v, Ord::cmp);
            assert_eq!(expected, v, "{len}");
        }
    }
}

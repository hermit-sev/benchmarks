import time
start = time.perf_counter()

import itertools
import random
from functools import lru_cache
from os import environ

import numpy as np


random.seed(1)
np.random.seed(1)

nx, ny = 1000, 1000
nxs, nys = 100, 100

TYPES1 = [
    'int16', 'float16',
    'int32', 'float32',
    'int64', 'float64', 'complex64',
    'complex128',
]


if "HERMIT_SNAPSHOT" in environ:
    from _hermit import snapshot
    print("Calling snapshot() from bench.py")
    snapshot()
    start = time.perf_counter()
    print("snapshot() returned from bench.py")

@lru_cache(typed=True)
def get_values():
    rnd = np.random.RandomState(1804169117)
    return np.tile(rnd.uniform(0, 100, size=nx * ny // 10), 10)


@lru_cache(typed=True)
def get_square(dtype):
    values = get_values()
    arr = values.astype(dtype=dtype).reshape((nx, ny))
    if arr.dtype.kind == 'c':
        arr += arr.T * 1j
    return arr


@lru_cache(typed=True)
def get_square_(dtype):
    return get_square(dtype)[:nxs, :nys]


@lru_cache(typed=True)
def get_squares_():
    return {t: get_square_(t) for t in sorted(TYPES1)}


@lru_cache(typed=True)
def get_indexes():
    indexes = list(range(nx))
    indexes.pop(5)
    indexes.pop(95)
    return np.array(indexes)


@lru_cache(typed=True)
def get_indexes_rand():
    indexes_rand = get_indexes().tolist()
    random.Random(1).shuffle(indexes_rand)
    return np.array(indexes_rand)


class Benchmark:
    pass


class Eindot(Benchmark):
    def setup(self):
        self.a = np.arange(60000.0).reshape(150, 400)
        self.ac = self.a.copy()
        self.at = self.a.T
        self.atc = self.a.T.copy()
        self.b = np.arange(240000.0).reshape(400, 600)
        self.c = np.arange(600)
        self.d = np.arange(400)

        self.a3 = np.arange(480000.).reshape(60, 80, 100)
        self.b3 = np.arange(192000.).reshape(80, 60, 40)

    def time_dot_a_b(self):
        np.dot(self.a, self.b)

    def time_dot_d_dot_b_c(self):
        np.dot(self.d, np.dot(self.b, self.c))

    def time_dot_trans_a_at(self):
        np.dot(self.a, self.at)

    def time_dot_trans_a_atc(self):
        np.dot(self.a, self.atc)

    def time_dot_trans_at_a(self):
        np.dot(self.at, self.a)

    def time_dot_trans_atc_a(self):
        np.dot(self.atc, self.a)

    def time_einsum_i_ij_j(self):
        np.einsum('i,ij,j', self.d, self.b, self.c)

    def time_einsum_ij_jk_a_b(self):
        np.einsum('ij,jk', self.a, self.b)

    def time_einsum_ijk_jil_kl(self):
        np.einsum('ijk,jil->kl', self.a3, self.b3)

    def time_inner_trans_a_a(self):
        np.inner(self.a, self.a)

    def time_inner_trans_a_ac(self):
        np.inner(self.a, self.ac)

    def time_matmul_a_b(self):
        np.matmul(self.a, self.b)

    def time_matmul_d_matmul_b_c(self):
        np.matmul(self.d, np.matmul(self.b, self.c))

    def time_matmul_trans_a_at(self):
        np.matmul(self.a, self.at)

    def time_matmul_trans_a_atc(self):
        np.matmul(self.a, self.atc)

    def time_matmul_trans_at_a(self):
        np.matmul(self.at, self.a)

    def time_matmul_trans_atc_a(self):
        np.matmul(self.atc, self.a)

    def time_tensordot_a_b_axes_1_0_0_1(self):
        np.tensordot(self.a3, self.b3, axes=([1, 0], [0, 1]))


class Linalg(Benchmark):
    params = sorted(set(TYPES1) - {'float16'})
    param_names = ['dtype']

    def setup(self, typename):
        np.seterr(all='ignore')
        self.a = get_squares_()[typename]

    def time_svd(self, typename):
        np.linalg.svd(self.a)

    def time_pinv(self, typename):
        np.linalg.pinv(self.a)

    def time_det(self, typename):
        np.linalg.det(self.a)


class LinalgNorm(Benchmark):
    params = TYPES1
    param_names = ['dtype']

    def setup(self, typename):
        self.a = get_squares_()[typename]

    def time_norm(self, typename):
        np.linalg.norm(self.a)


class LinalgSmallArrays(Benchmark):
    def setup(self):
        self.array_3_3 = np.eye(3) + np.arange(9.).reshape((3, 3))
        self.array_3 = np.arange(3.)
        self.array_5 = np.arange(5.)
        self.array_5_5 = np.reshape(np.arange(25.), (5, 5))

    def time_norm_small_array(self):
        np.linalg.norm(self.array_5)

    def time_det_small_array(self):
        np.linalg.det(self.array_5_5)

    def time_det_3x3(self):
        np.linalg.det(self.array_3_3)

    def time_solve_3x3(self):
        np.linalg.solve(self.array_3_3, self.array_3)

    def time_eig_3x3(self):
        np.linalg.eig(self.array_3_3)


class Lstsq(Benchmark):
    def setup(self):
        self.a = get_squares_()['float64']
        self.b = get_indexes_rand()[:100].astype(np.float64)

    def time_numpy_linalg_lstsq_a__b_float64(self):
        np.linalg.lstsq(self.a, self.b, rcond=-1)


class Einsum(Benchmark):
    param_names = ['dtype']
    params = [[np.float32, np.float64]]

    def setup(self, dtype):
        self.one_dim_small = np.arange(600, dtype=dtype)
        self.one_dim = np.arange(3000, dtype=dtype)
        self.one_dim_big = np.arange(480000, dtype=dtype)
        self.two_dim_small = np.arange(1200, dtype=dtype).reshape(30, 40)
        self.two_dim = np.arange(240000, dtype=dtype).reshape(400, 600)
        self.three_dim_small = np.arange(10000, dtype=dtype).reshape(10, 100, 10)
        self.three_dim = np.arange(24000, dtype=dtype).reshape(20, 30, 40)
        self.non_contiguous_dim1_small = np.arange(1, 80, 2, dtype=dtype)
        self.non_contiguous_dim1 = np.arange(1, 4000, 2, dtype=dtype)
        self.non_contiguous_dim2 = np.arange(1, 2400, 2, dtype=dtype).reshape(30, 40)
        self.non_contiguous_dim3 = np.arange(1, 48000, 2, dtype=dtype).reshape(20, 30, 40)

    def time_einsum_outer(self, dtype):
        np.einsum("i,j", self.one_dim, self.one_dim, optimize=True)

    def time_einsum_multiply(self, dtype):
        np.einsum("..., ...", self.two_dim_small, self.three_dim, optimize=True)

    def time_einsum_sum_mul(self, dtype):
        np.einsum(",i...->", 300, self.three_dim_small, optimize=True)

    def time_einsum_sum_mul2(self, dtype):
        np.einsum("i...,->", self.three_dim_small, 300, optimize=True)

    def time_einsum_mul(self, dtype):
        np.einsum("i,->i", self.one_dim_big, 300, optimize=True)

    def time_einsum_contig_contig(self, dtype):
        np.einsum("ji,i->", self.two_dim, self.one_dim_small, optimize=True)

    def time_einsum_contig_outstride0(self, dtype):
        np.einsum("i->", self.one_dim_big, optimize=True)

    def time_einsum_noncon_outer(self, dtype):
        np.einsum("i,j", self.non_contiguous_dim1, self.non_contiguous_dim1, optimize=True)

    def time_einsum_noncon_multiply(self, dtype):
        np.einsum("..., ...", self.non_contiguous_dim2, self.non_contiguous_dim3, optimize=True)

    def time_einsum_noncon_sum_mul(self, dtype):
        np.einsum(",i...->", 300, self.non_contiguous_dim3, optimize=True)

    def time_einsum_noncon_sum_mul2(self, dtype):
        np.einsum("i...,->", self.non_contiguous_dim3, 300, optimize=True)

    def time_einsum_noncon_mul(self, dtype):
        np.einsum("i,->i", self.non_contiguous_dim1, 300, optimize=True)

    def time_einsum_noncon_contig_contig(self, dtype):
        np.einsum("ji,i->", self.non_contiguous_dim2, self.non_contiguous_dim1_small, optimize=True)

    def time_einsum_noncon_contig_outstride0(self, dtype):
        np.einsum("i->", self.non_contiguous_dim1, optimize=True)


class LinAlgTransposeVdot(Benchmark):
    params = [[(16, 16), (32, 32), (64, 64)], TYPES1]
    param_names = ['shape', 'npdtypes']

    def setup(self, shape, npdtypes):
        self.xarg = np.random.uniform(-1, 1, np.dot(*shape)).reshape(shape)
        self.xarg = self.xarg.astype(npdtypes)
        self.x2arg = np.random.uniform(-1, 1, np.dot(*shape)).reshape(shape)
        self.x2arg = self.x2arg.astype(npdtypes)
        if npdtypes.startswith('complex'):
            self.xarg += self.xarg.T * 1j
            self.x2arg += self.x2arg.T * 1j

    def time_transpose(self, shape, npdtypes):
        np.transpose(self.xarg)

    def time_vdot(self, shape, npdtypes):
        np.vdot(self.xarg, self.x2arg)


class MatmulStrided(Benchmark):
    args = [
        (2, 2, 2, 1), (2, 2, 2, 10), (5, 5, 5, 1), (5, 5, 5, 10),
        (10, 10, 10, 1), (10, 10, 10, 10), (20, 20, 20, 1), (20, 20, 20, 10),
        (50, 50, 50, 1), (50, 50, 50, 10),
        (150, 150, 100, 1), (150, 150, 100, 10),
        (400, 400, 100, 1), (400, 400, 100, 10)
    ]

    param_names = ['configuration']

    def __init__(self):
        self.args_map = {
            'matmul_m%03d_p%03d_n%03d_bs%02d' % arg: arg for arg in self.args
        }
        self.params = [list(self.args_map.keys())]

    def setup(self, configuration):
        m, p, n, batch_size = self.args_map[configuration]
        self.a1raw = np.random.rand(batch_size * m * 2 * n).reshape(
            (batch_size, m, 2 * n)
        )
        self.a1 = self.a1raw[:, :, ::2]
        self.a2 = np.random.rand(batch_size * n * p).reshape(
            (batch_size, n, p)
        )

    def time_matmul(self, configuration):
        return np.matmul(self.a1, self.a2)


STRESS_DURATION = 0.01

BENCHES = [
    LinalgSmallArrays(),
    LinalgNorm(),
    LinAlgTransposeVdot(),
    Lstsq(),
    Einsum(),
    Eindot(),
    Linalg(),
    MatmulStrided(),
]


def _time_methods(bench):
    return [
        getattr(bench, name)
        for name in sorted(dir(bench))
        if name.startswith("time_") and callable(getattr(bench, name))
    ]


def _items_for_bench(bench):
    items = []
    methods = _time_methods(bench)
    params = getattr(bench, "params", None)
    if params is None:
        for method in methods:
            items.append((bench, method, None))
    elif type(params[0]) is list:
        for params_zip in itertools.product(*params):
            for method in methods:
                items.append((bench, method, params_zip))
    else:
        for p in params:
            for method in methods:
                items.append((bench, method, p))
    return items


def _build_work_items():
    per_bench = [_items_for_bench(bench) for bench in BENCHES]
    work = []
    for i in range(max(len(items) for items in per_bench)):
        for items in per_bench:
            if i < len(items):
                work.append(items[i])
    return work


def _ensure_setup(bench, params, prepared):
    key = (id(bench), params)
    if key in prepared:
        return
    setup = getattr(bench, "setup", None)
    if setup:
        if params is None:
            setup()
        elif type(params) is tuple:
            setup(*params)
        else:
            setup(params)
    prepared[key] = True


def _invoke(method, params):
    if params is None:
        method()
    elif type(params) is tuple:
        method(*params)
    else:
        method(params)


def run_stress(duration=STRESS_DURATION):
    work = _build_work_items()
    prepared = {}
    seen = set()
    prep_start = time.perf_counter()
    for bench, _, params in work:
        key = (id(bench), params)
        if key not in seen:
            _ensure_setup(bench, params, prepared)
            seen.add(key)
    prep_time = time.perf_counter() - prep_start

    t0 = time.perf_counter()
    ops = 0
    i = 0
    while time.perf_counter() - t0 < duration:
        _, method, params = work[i % len(work)]
        _invoke(method, params)
        ops += 1
        i += 1
    return time.perf_counter() - t0, ops, prep_time


print("-" * 30)
print("Workload, Duration (s), Operations")
stress_start = time.perf_counter()
elapsed, operations, prep_time = run_stress()
print(f"Linalg stress, {elapsed:.6f}, {operations}")
print(f"Prep time: {prep_time:.6f}s")
print(f"Import time: {stress_start - start:.6f}s")
print(f"Total time: {time.perf_counter() - start:.6f}s")
print("-" * 30)

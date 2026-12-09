// Package wasmpool compiles a wasm32-wasip1 reactor module once in wazero v1.12.0 and runs calls on a bounded set of
// its instances: the formula Gear's wasmpool (github.com/ZhijieGears/formula, commit 3b68742) as it is.
package wasmpool

import (
	"context"
	"crypto/rand"
	"errors"
	"fmt"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/api"
	"github.com/tetratelabs/wazero/imports/wasi_snapshot_preview1"
)

type Instance struct {
	Mod       api.Module
	funcs     map[string]api.Function
	alloc     api.Function
	free      api.Function
	freeSized bool
}

func (in *Instance) Func(name string) api.Function { return in.funcs[name] }

type Pool struct {
	name      string
	rt        wazero.Runtime
	compiled  wazero.CompiledModule
	exports   []string
	alloc     string
	free      string
	freeSized bool
	init      func(ctx context.Context, in *Instance) error
	system    bool
	idle      chan *Instance
	slots     chan struct{}
}

type Config struct {
	Name      string
	Alloc     string
	Free      string
	FreeSized bool
	Exports   []string
	Instances int
	Init      func(ctx context.Context, in *Instance) error
	Host      func(ctx context.Context, rt wazero.Runtime) error
	System    bool
}

func New(wasm []byte, c Config) (*Pool, error) {
	if c.Instances < 1 {
		return nil, fmt.Errorf("%s: %d instances", c.Name, c.Instances)
	}
	ctx := context.Background()
	rt := wazero.NewRuntimeWithConfig(ctx, wazero.NewRuntimeConfig().WithCoreFeatures(api.CoreFeaturesV2))
	if _, err := wasi_snapshot_preview1.Instantiate(ctx, rt); err != nil {
		return nil, err
	}
	if c.Host != nil {
		if err := c.Host(ctx, rt); err != nil {
			return nil, err
		}
	}
	compiled, err := rt.CompileModule(ctx, wasm)
	if err != nil {
		return nil, err
	}
	return &Pool{
		name: c.Name, rt: rt, compiled: compiled, exports: c.Exports, alloc: c.Alloc, free: c.Free, freeSized: c.FreeSized,
		init: c.Init, system: c.System, idle: make(chan *Instance, c.Instances), slots: make(chan struct{}, c.Instances),
	}, nil
}

func (p *Pool) newInstance() (*Instance, error) {
	mc := wazero.NewModuleConfig().WithName("").WithStartFunctions("_initialize")
	if p.system {
		mc = mc.WithSysWalltime().WithSysNanotime().WithSysNanosleep().WithRandSource(rand.Reader)
	}
	mod, err := p.rt.InstantiateModule(context.Background(), p.compiled, mc)
	if err != nil {
		return nil, err
	}
	in := &Instance{Mod: mod, funcs: map[string]api.Function{}}
	for _, name := range append([]string{p.alloc, p.free}, p.exports...) {
		f := mod.ExportedFunction(name)
		if f == nil {
			_ = mod.Close(context.Background())
			return nil, fmt.Errorf("%s lacks the export %s", p.name, name)
		}
		in.funcs[name] = f
	}
	in.alloc, in.free, in.freeSized = in.funcs[p.alloc], in.funcs[p.free], p.freeSized
	if p.init != nil {
		if err := p.init(context.Background(), in); err != nil {
			_ = mod.Close(context.Background())
			return nil, err
		}
	}
	return in, nil
}

func (p *Pool) With(ctx context.Context, keep func(error) bool, f func(in *Instance) error) error {
	var in *Instance
	select {
	case in = <-p.idle:
	default:
		select {
		case in = <-p.idle:
		case p.slots <- struct{}{}:
			var err error
			if in, err = p.newInstance(); err != nil {
				<-p.slots
				return err
			}
		case <-ctx.Done():
			return ctx.Err()
		}
	}
	if err := f(in); err != nil {
		if keep == nil || !keep(err) {
			_ = in.Mod.Close(context.Background())
			<-p.slots
			return err
		}
		p.idle <- in
		return err
	}
	p.idle <- in
	return nil
}

type Buf struct {
	P, N uint32
}

func (in *Instance) Put(ctx context.Context, b []byte, n int) (Buf, error) {
	n = max(n, len(b), 1)
	res, err := in.alloc.Call(ctx, uint64(n))
	if err != nil {
		return Buf{}, err
	}
	buf := Buf{P: uint32(res[0]), N: uint32(n)} //nolint:gosec // a wasm32 pointer and a length the module accepted
	if buf.P == 0 {
		return Buf{}, errors.New("the module is out of memory")
	}
	if !in.Mod.Memory().Write(buf.P, b) {
		return Buf{}, errors.New("buffer outside the module's memory")
	}
	return buf, nil
}

func (in *Instance) Read(b Buf, n uint32) ([]byte, error) {
	v, ok := in.Mod.Memory().Read(b.P, n)
	if !ok {
		return nil, errors.New("buffer outside the module's memory")
	}
	return append([]byte(nil), v...), nil
}

func (in *Instance) Release(ctx context.Context, bufs ...Buf) {
	for _, b := range bufs {
		if b.P == 0 {
			continue
		}
		if in.freeSized {
			_, _ = in.free.Call(ctx, uint64(b.P), uint64(b.N))
		} else {
			_, _ = in.free.Call(ctx, uint64(b.P))
		}
	}
}

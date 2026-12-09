package ops

import (
	"bytes"
	"context"

	"github.com/pdfcpu/pdfcpu/pkg/api"
	"github.com/pdfcpu/pdfcpu/pkg/pdfcpu/model"

	"github.com/ZhijieGears/pdf/gen"
)

// EncryptOptions are encrypt's parameters (contract/openapi.yaml EncryptRequest).
type EncryptOptions struct {
	User, Owner string
	AES128      bool
	Deny        map[string]bool
}

// permissionBits are the bits of table 22 (ISO 32000-1 7.6.3.2) a permission grants; pdfcpu v0.16.4's
// PermissionsNone (0xF0C3) holds the bits that are always set.
var permissionBits = [...]struct {
	name string
	bit  model.PermissionFlags
}{
	{"print", model.PermissionPrintRev2},
	{"modify", model.PermissionModify},
	{"copy", model.PermissionExtract},
	{"annotate", model.PermissionModAnnFillForm},
	{"fill_forms", model.PermissionFillRev3},
	{"accessibility", model.PermissionExtractRev3},
	{"assemble", model.PermissionAssembleRev3},
	{"print_high", model.PermissionPrintRev3},
}

// Encrypt is encrypt (contract/openapi.yaml).
func Encrypt(b []byte, password string, l Limits, o EncryptOptions) gen.FileResult {
	plain, p := Decrypt(b, password, l)
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	d, p := Open(plain, "", l)
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	// pdfcpu v0.16.4 encrypts while writing when the command is ENCRYPT (write.go setupEncryption).
	d.Ctx.Cmd = model.ENCRYPT
	d.Ctx.UserPW, d.Ctx.OwnerPW = o.User, o.Owner
	d.Ctx.EncryptUsingAES = true
	d.Ctx.EncryptKeyLength = 256
	if o.AES128 {
		d.Ctx.EncryptKeyLength = 128
	}
	d.Ctx.Permissions = model.PermissionsNone
	for _, p := range permissionBits {
		if !o.Deny[p.name] {
			d.Ctx.Permissions |= p.bit
		}
	}
	out, p := d.Write()
	if p != "" {
		return gen.FileResult{Problems: []gen.FileProblem{p}}
	}
	return gen.FileResult{File: out}
}

// Decrypt writes a file without its encryption; a file that is not encrypted comes back as it is. Without the
// owner password the file's permissions must allow changing it (contract/openapi.yaml decrypt).
func Decrypt(b []byte, password string, l Limits) ([]byte, gen.FileProblem) {
	d, p := Open(b, password, l)
	if p != "" {
		return nil, p
	}
	if d.Ctx.E == nil {
		return b, ""
	}
	if !d.mayChange(b, password) {
		return nil, ProblemPermissions
	}
	d.Ctx.Cmd = model.DECRYPT
	return d.Write()
}

// mayChange says whether the document may be changed: opened with the owner password, or permissions that
// allow it (ISO 32000-1 table 22: bit 4, or bit 11 from revision 3).
func (d *Doc) mayChange(b []byte, password string) bool {
	e := d.Ctx.E
	if e == nil || e.P&(1<<3) != 0 || (e.R >= 3 && e.P&(1<<10) != 0) {
		return true
	}
	return d.isOwner(b, password)
}

// MayExtract says whether text and graphics may be extracted (contract/openapi.yaml FileProblem
// extraction_denied): the file is not encrypted, its permissions allow it (ISO 32000-1 table 22, bit 5), it was
// opened with the owner password, or the caller ignores the permissions.
func (d *Doc) MayExtract(b []byte, password string, ignore bool) bool {
	e := d.Ctx.E
	if ignore || e == nil || e.P&(1<<4) != 0 {
		return true
	}
	return d.isOwner(b, password)
}

// isOwner says whether password is the file's owner password. pdfcpu v0.16.4 tries the owner password first
// (read.go setupEncryptionKey); with a user password no password can match, it opens only when this is the owner
// password.
func (d *Doc) isOwner(b []byte, password string) bool {
	conf := Config(d.l, password)
	conf.UserPW = "\x00\x01 not a password"
	_, err := api.ReadContext(context.Background(), bytes.NewReader(b), conf)
	return err == nil
}

package main

func encrypted(method string, bits int, userPW bool, perms obj, pages ...obj) obj {
	return obj{"pages": pages, "encryption": obj{"method": method, "key_bits": bits, "user_password": userPW, "permissions": perms}}
}

func secretPage() obj { return shown(612, 792, 0, "") }

func cryptCases() (caseFile, caseFile) {
	a := sourceA()
	letterA := func(n int) obj { return shown(612, 792, 0, "Page A"+string(rune('0'+n))) }
	all := permissions(true, true, true, true, true, true, true, true)
	var enc []obj
	add := func(cases *[]obj, note string, in obj, params obj, result obj) {
		c := obj{"note": note, "input": in}
		if params != nil {
			c["params"] = params
		}
		for k, v := range result {
			c[k] = v
		}
		*cases = append(*cases, c)
	}
	restricted := obj{"owner_password": "owner", "user_password": "user", "permissions": obj{"copy": false, "modify": false}}
	both := rc4File("user", "owner")
	add(&enc, "AES-256 with both passwords, copying and changing denied", input(a), restricted, obj{
		"file": encrypted("aes", 256, true, permissions(true, false, false, true, true, true, true, true), letterA(1), letterA(2), letterA(3)),
	})
	secret := encrypted("aes", 256, true, permissions(true, false, false, true, true, true, true, true), secretPage())
	secret["metadata"] = obj{"title": "Secret", "xmp": false}
	add(&enc, "an RC4 file opened with its owner password, encrypted again", inputPW(both, "owner"), restricted, obj{"file": secret})
	add(&enc, "an RC4 file opened with its user password, which does not allow changing it", inputPW(both, "user"), restricted, obj{"problems": []string{"permissions"}})
	add(&enc, "not a PDF", input([]byte("x")), restricted, obj{"problems": []string{"not_pdf"}})
	add(&enc, "AES-128 with only an owner password", input(a), obj{"owner_password": "owner", "method": "aes128"}, obj{
		"file": encrypted("aes", 128, false, all, letterA(1), letterA(2), letterA(3)),
	})

	var dec []obj
	plainSecret := obj{"pages": []obj{secretPage()}, "metadata": obj{"title": "Secret", "xmp": false}}
	add(&dec, "RC4 with the owner password", inputPW(both, "owner"), nil, obj{"file": plainSecret})
	add(&dec, "RC4 with the user password, whose permissions do not allow changing the file", inputPW(both, "user"), nil, obj{"problems": []string{"permissions"}})
	add(&dec, "RC4 with only an owner password, opened without one: the same permissions", input(rc4File("", "owner")), nil, obj{"problems": []string{"permissions"}})
	add(&dec, "a wrong password", inputPW(both, "guess"), nil, obj{"problems": []string{"password"}})
	add(&dec, "a file that is not encrypted comes back as it is", input(a), nil, obj{"file": obj{"pages": []obj{letterA(1), letterA(2), letterA(3)}}})
	return caseFile{Operation: "encrypt", Cases: enc}, caseFile{Operation: "decrypt", Cases: dec}
}

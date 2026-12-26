  // `crypto.subtle`: as contas são de `cipher.rs` (`d.subtle`). Aqui ficam as chaves, os usos,
  // os formatos e os erros, com os nomes que o Chromium dá. Só existe em páginas https e nas
  // do próprio disco, como manda o contexto seguro.
  const keyFields = new WeakMap();
  let makingKey = false;
  const subtleNames = {
    "sha-1": "SHA-1", "sha-256": "SHA-256", "sha-384": "SHA-384", "sha-512": "SHA-512",
    hmac: "HMAC", "aes-cbc": "AES-CBC", "aes-gcm": "AES-GCM", pbkdf2: "PBKDF2", hkdf: "HKDF",
    ecdsa: "ECDSA", ecdh: "ECDH", x25519: "X25519",
  };
  const aesLengths = [128, 192, 256];
  const gcmTags = [32, 64, 96, 104, 112, 120, 128];
  // Os cabeçalhos DER de SPKI e PKCS#8 que se põem à frente das chaves.
  const hexBytes = (text) => Uint8Array.from(text.match(/../g).map((pair) => parseInt(pair, 16)));
  const headers = {
    ecPublic: hexBytes("3059301306072a8648ce3d020106082a8648ce3d030107034200"),
    ecPrivate: hexBytes("308187020100301306072a8648ce3d020106082a8648ce3d030107046d306b0201010420"),
    ecPrivateNoPublic: hexBytes("3041020100301306072a8648ce3d020106082a8648ce3d030107042730250201010420"),
    x25519Public: hexBytes("302a300506032b656e032100"),
    x25519Private: hexBytes("302e020100300506032b656e04220420"),
  };
  const sameBytes = (a, b) => a.length === b.length && a.every((byte, at) => byte === b[at]);
  const startsWith = (bytes, head) => bytes.length >= head.length && sameBytes(bytes.subarray(0, head.length), head);

  const subtleName = (algorithm) => {
    const source = typeof algorithm === "string" ? { name: algorithm } : algorithm;
    if (typeof source !== "object" || source === null) throw new TypeError("Algorithm must be a string or an object.");
    const name = subtleNames[String(source.name).toLowerCase()];
    if (name === undefined) throw failure("NotSupportedError", `Unrecognized algorithm name '${source.name}'.`);
    return { ...source, name };
  };
  const subtleHash = (hash) => {
    const found = subtleName(hash);
    if (!found.name.startsWith("SHA-")) throw failure("NotSupportedError", `Unrecognized hash '${found.name}'.`);
    return found.name;
  };
  const blockBits = (hash) => (hash === "SHA-384" || hash === "SHA-512" ? 1024 : 512);
  const bufferBytes = (source) => {
    if (ArrayBuffer.isView(source)) return new Uint8Array(source.buffer, source.byteOffset, source.byteLength).slice();
    if (source instanceof ArrayBuffer) return new Uint8Array(source).slice();
    throw new TypeError("Argument is not a BufferSource.");
  };
  const randomBytes = (size) => crypto.getRandomValues(new Uint8Array(size));
  const fresh = (out, message) => {
    if (out === null) throw failure("OperationError", message);
    return out;
  };
  const toBase64Url = (bytes) => {
    let text = "";
    for (let at = 0; at < bytes.length; at++) text += String.fromCharCode(bytes[at]);
    return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };
  const fromBase64Url = (text) => {
    if (typeof text !== "string") throw failure("DataError", "JWK value is not a string.");
    const padded = text.replace(/-/g, "+").replace(/_/g, "/");
    const binary = atob(padded + "===".slice((padded.length + 3) % 4));
    const bytes = new Uint8Array(binary.length);
    for (let at = 0; at < binary.length; at++) bytes[at] = binary.charCodeAt(at);
    return bytes;
  };
  const fieldsOf = (key) => {
    const fields = keyFields.get(key);
    if (fields === undefined) throw new TypeError("Illegal invocation");
    return fields;
  };
  const checkUsages = (usages, allowed, empty) => {
    const list = Array.from(usages);
    if (list.some((usage) => !allowed.includes(usage))) throw failure("SyntaxError", "Unsupported key usage for this algorithm.");
    if (empty && list.length === 0) throw failure("SyntaxError", "Key usages cannot be empty.");
    return list;
  };
  const makeKey = (fields) => {
    makingKey = true;
    let key;
    try {
      key = new CryptoKey();
    } finally {
      makingKey = false;
    }
    keyFields.set(key, fields);
    return key;
  };
  const requireUsage = (key, usage) => {
    const fields = fieldsOf(key);
    if (!fields.usages.includes(usage)) throw failure("InvalidAccessError", `Key does not support ${usage}.`);
    return fields;
  };
  const requireAlgorithm = (key, name) => {
    const fields = fieldsOf(key);
    if (fields.algorithm.name !== name) throw failure("InvalidAccessError", "Key algorithm does not match.");
    return fields;
  };

  class CryptoKey {
    constructor() {
      if (!makingKey) throw new TypeError("Illegal constructor");
    }
    get type() { return fieldsOf(this).type; }
    get extractable() { return fieldsOf(this).extractable; }
    get algorithm() { return { ...fieldsOf(this).algorithm }; }
    get usages() { return [...fieldsOf(this).usages]; }
  }

  // As chaves por dentro: segredos em `bytes`; de curva em `curve`, `pub` e `d`.
  const secretKey = (name, bytes, extractable, usages, length, hash) =>
    makeKey({ type: "secret", extractable, usages, algorithm: hash === undefined ? { name, length } : { name, length, hash: { name: hash } }, kind: "secret", bytes });
  const pointKey = (name, kind, curve, type, extractable, usages, pub, d) =>
    makeKey({ type, extractable, usages, algorithm: kind === "x25519" ? { name } : { name, namedCurve: curve }, kind, curve, pub, d });

  // Os resultados em `d.subtle` vêm como bytes, e um `null` quer dizer que a conta não deu.
  const deriveBitsSync = (algorithm, baseKey, length, usage) => {
    const { name } = algorithm;
    if (name === "PBKDF2") {
      const base = requireUsage(baseKey, usage);
      requireAlgorithm(baseKey, "PBKDF2");
      if (length === null || length === undefined || length === 0 || length % 8 !== 0) throw failure("OperationError", "PBKDF2 needs a length in bits, a multiple of 8.");
      const hash = subtleHash(algorithm.hash);
      const iterations = Number(algorithm.iterations);
      if (!(iterations >= 1)) throw failure("OperationError", "PBKDF2 needs at least one iteration.");
      const salt = bufferBytes(algorithm.salt);
      const out = fresh(d.subtle("pbkdf2", hash, base.bytes, salt, iterations, length / 8), "PBKDF2 failed.");
      return out;
    }
    if (name === "HKDF") {
      const base = requireUsage(baseKey, usage);
      requireAlgorithm(baseKey, "HKDF");
      if (length === null || length === undefined || length === 0 || length % 8 !== 0) throw failure("OperationError", "HKDF needs a length in bits, a multiple of 8.");
      const hash = subtleHash(algorithm.hash);
      return fresh(d.subtle("hkdf", hash, base.bytes, bufferBytes(algorithm.salt), bufferBytes(algorithm.info), length / 8), "HKDF failed.");
    }
    if (name === "ECDH" || name === "X25519") {
      const base = requireUsage(baseKey, usage);
      requireAlgorithm(baseKey, name);
      const peer = fieldsOf(algorithm.public);
      if (algorithm.public.type !== "public") throw failure("InvalidAccessError", "The peer key must be a public key.");
      if (peer.kind !== base.kind || peer.curve !== base.curve) throw failure("InvalidAccessError", "The peer key is of another kind.");
      const shared = name === "ECDH" ? d.subtle("ecdh", "P-256", base.d, peer.pub) : d.subtle("x25519", base.d, peer.pub);
      const secret = fresh(shared, "The key agreement failed.");
      if (length === null || length === undefined) return secret;
      const bits = Number(length);
      if (bits % 8 !== 0 || bits / 8 > secret.length) throw failure("OperationError", "The length is too big for this key agreement.");
      return secret.slice(0, bits / 8);
    }
    throw failure("InvalidAccessError", "This key cannot derive bits.");
  };

  // AES-CBC e AES-GCM, cifrar e decifrar: a mesma conta, com o sentido dado.
  const cipherBody = (algorithm, key, data, encrypt) => {
    const algo = subtleName(algorithm);
    const usage = encrypt ? "encrypt" : "decrypt";
    const fields = requireUsage(key, usage);
    if (algo.name !== "AES-CBC" && algo.name !== "AES-GCM") throw failure("NotSupportedError", `Algorithm '${algo.name}' cannot ${usage}.`);
    requireAlgorithm(key, algo.name);
    const iv = bufferBytes(algo.iv);
    const body = bufferBytes(data);
    if (algo.name === "AES-CBC") {
      if (iv.length !== 16) throw failure("OperationError", "AES-CBC needs a 16-byte IV.");
      return fresh(d.subtle("aes", "CBC", encrypt, fields.bytes, iv, body, new Uint8Array(0), 0), "The operation failed.").buffer;
    }
    const tagBits = algo.tagLength === undefined ? 128 : Number(algo.tagLength);
    if (!gcmTags.includes(tagBits) || iv.length === 0) throw failure("OperationError", "AES-GCM needs a valid IV and tag length.");
    const aad = algo.additionalData === undefined ? new Uint8Array(0) : bufferBytes(algo.additionalData);
    return fresh(d.subtle("aes", "GCM", encrypt, fields.bytes, iv, body, aad, tagBits / 8), "The operation failed.").buffer;
  };

  class SubtleCrypto {
    async digest(algorithm, data) {
      const hash = subtleHash(algorithm);
      return fresh(d.subtle("digest", hash, data), "The digest failed.").buffer;
    }

    async generateKey(algorithm, extractable, usages) {
      const algo = subtleName(algorithm);
      if (algo.name === "HMAC") {
        const hash = subtleHash(algo.hash);
        const list = checkUsages(usages, ["sign", "verify"], true);
        const bits = algo.length === undefined ? blockBits(hash) : Number(algo.length);
        if (!(bits > 0)) throw failure("OperationError", "HMAC needs a key length.");
        return secretKey("HMAC", randomBytes(Math.ceil(bits / 8)), extractable, list, bits, hash);
      }
      if (algo.name === "AES-CBC" || algo.name === "AES-GCM") {
        const list = checkUsages(usages, ["encrypt", "decrypt", "wrapKey", "unwrapKey"], true);
        if (!aesLengths.includes(algo.length)) throw failure("OperationError", "AES needs a key length of 128, 192 or 256 bits.");
        return secretKey(algo.name, randomBytes(algo.length / 8), extractable, list, algo.length);
      }
      if (algo.name === "ECDSA" || algo.name === "ECDH") {
        if (algo.namedCurve !== "P-256") throw failure("NotSupportedError", "Only the P-256 curve is supported.");
        const allowed = algo.name === "ECDSA" ? ["sign", "verify"] : ["deriveKey", "deriveBits"];
        const list = checkUsages(usages, allowed, true);
        const made = fresh(d.subtle("ec-generate", "P-256", randomBytes(32)), "The key pair could not be made.");
        const secret = made.slice(0, 32);
        const pub = made.slice(32);
        const publicUsages = algo.name === "ECDSA" ? list.filter((usage) => usage === "verify") : [];
        const privateUsages = list.filter((usage) => usage !== "verify");
        return {
          publicKey: pointKey(algo.name, "ec", "P-256", "public", true, publicUsages, pub, null),
          privateKey: pointKey(algo.name, "ec", "P-256", "private", extractable, privateUsages, pub, secret),
        };
      }
      if (algo.name === "X25519") {
        const list = checkUsages(usages, ["deriveKey", "deriveBits"], true);
        const secret = randomBytes(32);
        const pub = fresh(d.subtle("x25519-public", secret), "The key pair could not be made.");
        return {
          publicKey: pointKey("X25519", "x25519", undefined, "public", true, [], pub, null),
          privateKey: pointKey("X25519", "x25519", undefined, "private", extractable, list, pub, secret),
        };
      }
      throw failure("NotSupportedError", `Algorithm '${algo.name}' cannot generate keys here.`);
    }

    async importKey(format, keyData, algorithm, extractable, usages) {
      const algo = subtleName(algorithm);
      const { name } = algo;
      if (name === "PBKDF2" || name === "HKDF") {
        if (format !== "raw") throw failure("NotSupportedError", `${name} keys are imported as raw.`);
        if (extractable) throw failure("SyntaxError", `${name} keys cannot be extractable.`);
        return secretKey(name, bufferBytes(keyData), false, checkUsages(usages, ["deriveKey", "deriveBits"], true), undefined);
      }
      const allowed = {
        HMAC: ["sign", "verify"],
        "AES-CBC": ["encrypt", "decrypt", "wrapKey", "unwrapKey"],
        "AES-GCM": ["encrypt", "decrypt", "wrapKey", "unwrapKey"],
        ECDSA: ["sign", "verify"],
        ECDH: ["deriveKey", "deriveBits"],
        X25519: ["deriveKey", "deriveBits"],
      }[name];
      if (format === "raw") {
        const bytes = bufferBytes(keyData);
        if (name === "HMAC") {
          if (bytes.length === 0) throw failure("DataError", "HMAC keys cannot be empty.");
          return secretKey(name, bytes, extractable, checkUsages(usages, allowed, true), bytes.length * 8, subtleHash(algo.hash));
        }
        if (name === "AES-CBC" || name === "AES-GCM") {
          if (!aesLengths.includes(bytes.length * 8)) throw failure("DataError", "AES keys must be 128, 192 or 256 bits.");
          return secretKey(name, bytes, extractable, checkUsages(usages, allowed, true), bytes.length * 8);
        }
        if (name === "ECDSA" || name === "ECDH") {
          if (bytes.length !== 65 || !d.subtle("ec-check", "P-256", bytes)) throw failure("DataError", "The public key is not a point on P-256.");
          return pointKey(name, "ec", "P-256", "public", extractable, checkUsages(usages, allowed, false), bytes, null);
        }
        if (name === "X25519") {
          if (bytes.length !== 32) throw failure("DataError", "X25519 public keys are 32 bytes.");
          return pointKey(name, "x25519", undefined, "public", extractable, checkUsages(usages, allowed, false), bytes, null);
        }
      }
      if (format === "spki") {
        const bytes = bufferBytes(keyData);
        if ((name === "ECDSA" || name === "ECDH") && startsWith(bytes, headers.ecPublic) && bytes.length === headers.ecPublic.length + 65) {
          const point = bytes.slice(headers.ecPublic.length);
          if (!d.subtle("ec-check", "P-256", point)) throw failure("DataError", "The public key is not a point on P-256.");
          return pointKey(name, "ec", "P-256", "public", extractable, checkUsages(usages, allowed, false), point, null);
        }
        if (name === "X25519" && startsWith(bytes, headers.x25519Public) && bytes.length === headers.x25519Public.length + 32) {
          return pointKey(name, "x25519", undefined, "public", extractable, checkUsages(usages, allowed, false), bytes.slice(headers.x25519Public.length), null);
        }
        throw failure("DataError", "The SPKI key is not valid for this algorithm.");
      }
      if (format === "pkcs8") {
        const bytes = bufferBytes(keyData);
        if ((name === "ECDSA" || name === "ECDH") && startsWith(bytes, headers.ecPrivateNoPublic) && bytes.length === headers.ecPrivateNoPublic.length + 32) {
          const secret = bytes.slice(headers.ecPrivateNoPublic.length);
          const pub = d.subtle("ec-public", "P-256", secret);
          if (pub === null) throw failure("DataError", "The private key is not valid on P-256.");
          return pointKey(name, "ec", "P-256", "private", extractable, checkUsages(usages, allowed, true), pub, secret);
        }
        if ((name === "ECDSA" || name === "ECDH") && startsWith(bytes, headers.ecPrivate) && bytes.length === headers.ecPrivate.length + 32 + 70) {
          const secret = bytes.slice(headers.ecPrivate.length, headers.ecPrivate.length + 32);
          const pub = d.subtle("ec-public", "P-256", secret);
          if (pub === null) throw failure("DataError", "The private key is not valid on P-256.");
          return pointKey(name, "ec", "P-256", "private", extractable, checkUsages(usages, allowed, true), pub, secret);
        }
        if (name === "X25519" && startsWith(bytes, headers.x25519Private) && bytes.length === headers.x25519Private.length + 32) {
          const secret = bytes.slice(headers.x25519Private.length);
          const pub = fresh(d.subtle("x25519-public", secret), "The private key is not valid.");
          return pointKey(name, "x25519", undefined, "private", extractable, checkUsages(usages, allowed, true), pub, secret);
        }
        throw failure("DataError", "The PKCS#8 key is not valid for this algorithm.");
      }
      if (format === "jwk") {
        if (typeof keyData !== "object" || keyData === null) throw new TypeError("JWK must be an object.");
        if (extractable === false && keyData.ext === true) throw failure("DataError", "The JWK says it is extractable.");
        if (name === "HMAC" || name === "AES-CBC" || name === "AES-GCM") {
          if (keyData.kty !== "oct") throw failure("DataError", "The JWK is not a secret key.");
          const bytes = fromBase64Url(keyData.k);
          if (name === "HMAC" && bytes.length === 0) throw failure("DataError", "HMAC keys cannot be empty.");
          if (name !== "HMAC" && !aesLengths.includes(bytes.length * 8)) throw failure("DataError", "AES keys must be 128, 192 or 256 bits.");
          const hash = name === "HMAC" ? subtleHash(algo.hash) : undefined;
          return secretKey(name, bytes, extractable, checkUsages(usages, allowed, true), bytes.length * 8, hash);
        }
        if ((name === "ECDSA" || name === "ECDH") && keyData.kty === "EC" && keyData.crv === "P-256") {
          const x = fromBase64Url(keyData.x);
          const y = fromBase64Url(keyData.y);
          if (x.length !== 32 || y.length !== 32) throw failure("DataError", "The JWK point is not on P-256.");
          const pub = new Uint8Array(65);
          pub[0] = 4;
          pub.set(x, 1);
          pub.set(y, 33);
          if (!d.subtle("ec-check", "P-256", pub)) throw failure("DataError", "The JWK point is not on P-256.");
          if (keyData.d === undefined) return pointKey(name, "ec", "P-256", "public", extractable, checkUsages(usages, allowed, false), pub, null);
          const secret = fromBase64Url(keyData.d);
          return pointKey(name, "ec", "P-256", "private", extractable, checkUsages(usages, allowed, true), pub, secret);
        }
        if (name === "X25519" && keyData.kty === "OKP" && keyData.crv === "X25519") {
          const x = fromBase64Url(keyData.x);
          if (keyData.d === undefined) return pointKey(name, "x25519", undefined, "public", extractable, checkUsages(usages, allowed, false), x, null);
          const secret = fromBase64Url(keyData.d);
          return pointKey(name, "x25519", undefined, "private", extractable, checkUsages(usages, allowed, true), x, secret);
        }
        throw failure("DataError", "The JWK does not fit this algorithm.");
      }
      throw failure("NotSupportedError", `Key format '${format}' is not supported.`);
    }

    async exportKey(format, key) {
      const fields = fieldsOf(key);
      if (!fields.extractable) throw failure("InvalidAccessError", "The key is not extractable.");
      if (format === "raw") {
        if (fields.kind === "secret") return fields.bytes.slice().buffer;
        if (fields.type === "public") return fields.pub.slice().buffer;
        throw failure("InvalidAccessError", "Only public keys export as raw.");
      }
      if (format === "spki") {
        if (fields.type !== "public") throw failure("InvalidAccessError", "Only public keys export as SPKI.");
        if (fields.kind === "ec") return concat(headers.ecPublic, fields.pub).buffer;
        return concat(headers.x25519Public, fields.pub).buffer;
      }
      if (format === "pkcs8") {
        if (fields.type !== "private") throw failure("InvalidAccessError", "Only private keys export as PKCS#8.");
        if (fields.kind === "ec") return concat(headers.ecPrivate, fields.d, [0xa1, 0x44, 0x03, 0x42, 0x00], fields.pub).buffer;
        return concat(headers.x25519Private, fields.d).buffer;
      }
      if (format === "jwk") {
        const jwk = {};
        if (fields.kind === "secret") {
          const bits = fields.bytes.length * 8;
          const hash = fields.algorithm.hash?.name;
          jwk.kty = "oct";
          jwk.k = toBase64Url(fields.bytes);
          if (fields.algorithm.name === "HMAC") jwk.alg = `HS${hash.slice(4)}`;
          else jwk.alg = `A${bits}${fields.algorithm.name === "AES-GCM" ? "GCM" : "CBC"}`;
        } else if (fields.kind === "ec") {
          jwk.kty = "EC";
          jwk.crv = "P-256";
          jwk.x = toBase64Url(fields.pub.slice(1, 33));
          jwk.y = toBase64Url(fields.pub.slice(33));
          if (fields.type === "private") jwk.d = toBase64Url(fields.d);
        } else {
          jwk.kty = "OKP";
          jwk.crv = "X25519";
          jwk.x = toBase64Url(fields.pub);
          if (fields.type === "private") jwk.d = toBase64Url(fields.d);
        }
        jwk.key_ops = [...fields.usages];
        jwk.ext = true;
        return jwk;
      }
      throw failure("NotSupportedError", `Key format '${format}' is not supported.`);
    }

    async sign(algorithm, key, data) {
      const algo = subtleName(algorithm);
      if (algo.name === "HMAC") {
        const fields = requireUsage(key, "sign");
        requireAlgorithm(key, "HMAC");
        return fresh(d.subtle("hmac", fields.algorithm.hash.name, fields.bytes, data), "The signature failed.").buffer;
      }
      if (algo.name === "ECDSA") {
        const fields = requireUsage(key, "sign");
        requireAlgorithm(key, "ECDSA");
        if (fields.type !== "private") throw failure("InvalidAccessError", "Signing needs the private key.");
        const hash = subtleHash(algo.hash);
        return fresh(d.subtle("ecdsa-sign", "P-256", hash, fields.d, data, randomBytes(32)), "The signature failed.").buffer;
      }
      throw failure("NotSupportedError", `Algorithm '${algo.name}' cannot sign.`);
    }

    async verify(algorithm, key, signature, data) {
      const algo = subtleName(algorithm);
      if (algo.name === "HMAC") {
        const fields = requireUsage(key, "verify");
        requireAlgorithm(key, "HMAC");
        const expected = fresh(d.subtle("hmac", fields.algorithm.hash.name, fields.bytes, data), "The verification failed.");
        return sameBytes(expected, bufferBytes(signature));
      }
      if (algo.name === "ECDSA") {
        const fields = requireUsage(key, "verify");
        requireAlgorithm(key, "ECDSA");
        if (fields.type !== "public") throw failure("InvalidAccessError", "Verifying needs the public key.");
        const hash = subtleHash(algo.hash);
        return d.subtle("ecdsa-verify", "P-256", hash, fields.pub, data, bufferBytes(signature)) === true;
      }
      throw failure("NotSupportedError", `Algorithm '${algo.name}' cannot verify.`);
    }

    async encrypt(algorithm, key, data) {
      return cipherBody(algorithm, key, data, true);
    }

    async decrypt(algorithm, key, data) {
      return cipherBody(algorithm, key, data, false);
    }

    async deriveBits(algorithm, baseKey, length) {
      return deriveBitsSync(subtleName(algorithm), baseKey, length, "deriveBits").buffer;
    }

    async deriveKey(algorithm, baseKey, derivedKeyType, extractable, usages) {
      const derived = subtleName(derivedKeyType);
      const length = derived.name === "HMAC" ? (derived.length === undefined ? blockBits(subtleHash(derived.hash)) : derived.length) : derived.length;
      const bits = deriveBitsSync(subtleName(algorithm), baseKey, length, "deriveKey");
      const usable = checkUsages(usages, derived.name === "HMAC" ? ["sign", "verify"] : ["encrypt", "decrypt", "wrapKey", "unwrapKey"], true);
      if (derived.name === "HMAC") return secretKey("HMAC", bits, extractable, usable, bits.length * 8, subtleHash(derived.hash));
      if (derived.name === "AES-CBC" || derived.name === "AES-GCM") {
        if (!aesLengths.includes(bits.length * 8)) throw failure("OperationError", "AES needs a key length of 128, 192 or 256 bits.");
        return secretKey(derived.name, bits, extractable, usable, bits.length * 8);
      }
      throw failure("NotSupportedError", `Algorithm '${derived.name}' cannot be derived here.`);
    }

    async wrapKey() { throw failure("NotSupportedError", "wrapKey is not supported."); }
    async unwrapKey() { throw failure("NotSupportedError", "unwrapKey is not supported."); }
  }

  const concat = (...parts) => {
    const out = new Uint8Array(parts.reduce((all, part) => all + part.length, 0));
    let at = 0;
    for (const part of parts) {
      out.set(part, at);
      at += part.length;
    }
    return out;
  };
  const subtle = new SubtleCrypto();
  Object.defineProperty(crypto, "subtle", {
    get: () => (location.protocol === "https:" || location.protocol === "file:" ? subtle : undefined),
    enumerable: true,
    configurable: true,
  });

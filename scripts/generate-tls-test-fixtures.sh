#!/bin/sh
set -eu
umask 077
dir="$1"
mkdir -p "$dir"
cd "$dir"
openssl req -x509 -newkey rsa:2048 -nodes -sha256 -days 2 \
  -subj '/CN=ShareCraft CI root' \
  -addext 'basicConstraints=critical,CA:TRUE,pathlen:0' \
  -addext 'keyUsage=critical,keyCertSign,cRLSign' \
  -keyout ca.pem -out ca.crt
openssl req -new -newkey rsa:2048 -nodes -sha256 \
  -subj '/CN=localhost' -keyout server.pem -out server.csr
printf '%s\n' 'basicConstraints=critical,CA:FALSE' 'keyUsage=critical,digitalSignature' \
  'extendedKeyUsage=serverAuth' 'subjectAltName=DNS:localhost,IP:127.0.0.1' > leaf.ext
openssl x509 -req -in server.csr -CA ca.crt -CAkey ca.pem -CAcreateserial \
  -days 2 -sha256 -extfile leaf.ext -out server.crt
openssl x509 -in ca.crt -outform DER -out ca.der
openssl x509 -in server.crt -outform DER -out server.der
openssl pkcs8 -topk8 -nocrypt -in server.pem -outform DER -out server.pk8
openssl req -x509 -newkey rsa:2048 -nodes -sha256 -days 2 \
  -subj '/CN=Unrelated CI root' -addext 'basicConstraints=critical,CA:TRUE' \
  -addext 'keyUsage=critical,keyCertSign,cRLSign' \
  -keyout other.pem -out other.crt
openssl x509 -in other.crt -outform DER -out other.der
rm -f ca.pem server.pem other.pem server.csr ca.srl leaf.ext ca.crt server.crt other.crt

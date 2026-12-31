// Runs in the page's own world, before anything of the page's does, and in the frames within it too.
//
// macOS gives passkeys to browsers and to nobody else. In Tint's web view Google found the interface
// for them, asked for one, and ended in "Something went wrong. Make sure Bluetooth is on". Where the
// interface isn't there Google asks for the password instead, as it does in any browser without it.
//
// `self.origin` and not the address: an empty frame has its parent's.
if (/^https:\/\/accounts\.(google\.com|youtube\.com|google\.(com?\.)?[a-z]{2})$/.test(self.origin)) {
  delete window.PublicKeyCredential;
}

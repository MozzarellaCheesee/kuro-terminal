"""Package Kuro's logo as direct, chunked Kitty PNG data."""
import base64, pathlib, sys
data = base64.b64encode(pathlib.Path('../dist/dotfiles/avatar.png').read_bytes())
with open(sys.argv[1], 'wb') as out:
    for off in range(0,len(data),4096):
        opt = b'a=T,f=100,t=d,c=26,r=12,C=1,q=2,' if off == 0 else b''
        out.write(b'\x1b_G'+opt+(b'm=1;' if off+4096<len(data) else b'm=0;')+data[off:off+4096]+b'\x1b\\')

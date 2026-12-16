# Pictures for the heap measurement of the custom sleep image, at the largest size the reader
# converts (2048 x 3072): a baseline JPEG (4:2:0), a progressive JPEG under the 512 KiB the
# progressive decoder takes, and an RGBA PNG. A smooth gradient with a little noise, so that the
# decoders do real work and the progressive file stays small.
import sys
from PIL import Image, ImageChops

width, height = 2048, 3072
out = sys.argv[1]
gradient = Image.linear_gradient("L").resize((width, height))
noise = Image.effect_noise((width, height), 24)
gray = ImageChops.add(gradient, noise, scale=2.0)
picture = Image.merge("RGB", (gray, gradient, gradient.transpose(Image.Transpose.ROTATE_180)))
picture.save(f"{out}/baseline.jpg", quality=85, subsampling=2)
picture.save(f"{out}/progressive.jpg", quality=40, subsampling=2, progressive=True)
picture.putalpha(gradient)
picture.save(f"{out}/rgba.png")

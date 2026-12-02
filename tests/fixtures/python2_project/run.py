# A script outside the package: `import shapes.draw` is absolute.
import shapes.draw

shapes.draw.draw([])
shapes.draw.paint([])                   # error: no attribute `paint`

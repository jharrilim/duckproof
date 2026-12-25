class Span:
    def ends(self, other):
        import kit

        return isinstance(other, kit.Epoch)

    def held(self):
        import kit

        return kit.plain.HELD

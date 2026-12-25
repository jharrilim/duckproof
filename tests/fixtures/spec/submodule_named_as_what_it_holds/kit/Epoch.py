class Epoch:
    def spans(self, other):
        import kit

        return isinstance(other, kit.Span)

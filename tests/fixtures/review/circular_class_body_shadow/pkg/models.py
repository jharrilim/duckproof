from pkg import config

class Model(object):
    @property
    def config(self):
        return self._config

    @config.setter
    def config(self, value):
        self._config = value

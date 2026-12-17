package context

import (
	"path/filepath"
	"testing"

	"github.com/spf13/cobra"
	"github.com/spf13/viper"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

func TestAddCommand_ForceOverwritesURLAndToken(t *testing.T) {
	viper.Reset()
	t.Cleanup(viper.Reset)

	configPath := filepath.Join(t.TempDir(), "config.json")
	viper.SetConfigFile(configPath)
	viper.SetConfigType("json")
	viper.Set("instances", []any{map[string]any{
		"name":    "example",
		"fqdn":    "https://old.example.invalid",
		"token":   "dummy-old",
		"default": false,
	}})
	require.NoError(t, viper.WriteConfigAs(configPath))

	cmd := &cobra.Command{Use: "test"}
	cmd.AddCommand(NewAddCommand())
	cmd.SetArgs([]string{
		"add", "--force", "example",
		"https://new.example.invalid", "dummy-new",
	})
	require.NoError(t, cmd.Execute())

	instances := viper.Get("instances").([]any)
	require.Len(t, instances, 1)
	instance := instances[0].(map[string]any)
	assert.Equal(t, "https://new.example.invalid", instance["fqdn"])
	assert.Equal(t, "dummy-new", instance["token"])
	assert.Equal(t, false, instance["default"])

	// The updated context must also be written to the config file.
	saved := viper.New()
	saved.SetConfigFile(configPath)
	saved.SetConfigType("json")
	require.NoError(t, saved.ReadInConfig())
	savedInstances := saved.Get("instances").([]any)
	require.Len(t, savedInstances, 1)
	assert.Equal(t, "https://new.example.invalid", savedInstances[0].(map[string]any)["fqdn"])
}

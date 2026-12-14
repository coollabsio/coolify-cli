package cli

import (
	"context"
	"errors"
	"fmt"
	"log"
	"os"
	"strings"
	"sync"

	"github.com/spf13/cobra"

	"github.com/coollabsio/coolify-cli/internal/api"
	"github.com/coollabsio/coolify-cli/internal/config"
	"github.com/coollabsio/coolify-cli/internal/oidc"
)

// URLEnv sets the instance URL without a saved context, for example in CI.
const URLEnv = "COOLIFY_URL"

// trustedPublishingTokens caches the access token of each instance URL for
// one run: an ID token can be exchanged only once. It is never saved.
var trustedPublishingTokens sync.Map

// GetAPIClient creates an API client from command flags or config
func GetAPIClient(cmd *cobra.Command) (*api.Client, error) {
	token, _ := cmd.Flags().GetString("token")
	debug, _ := cmd.Flags().GetBool("debug")

	instance, err := currentInstance(cmd)
	if err != nil {
		return nil, err
	}

	// Precedence: --token, then the token of the context, then trusted publishing.
	if token == "" {
		token = instance.Token
	}
	if token == "" {
		token, err = trustedPublishingToken(cmd.Context(), instance.FQDN)
		if err != nil {
			return nil, err
		}
		if debug && token != "" {
			log.Println("Using a short-lived API token from trusted publishing (OIDC)")
		}
	}

	return api.NewClient(instance.FQDN, token, api.WithDebug(debug)), nil
}

// CurrentContextName returns the name of the context the command talks to:
// the --context flag, or the default context.
func CurrentContextName(cmd *cobra.Command) (string, error) {
	instance, err := currentInstance(cmd)
	if err != nil {
		return "", err
	}
	return instance.Name, nil
}

// trustedPublishingToken exchanges the OIDC ID token of the CI job for an API
// token. Without a CI OIDC source it returns an empty token, as before.
func trustedPublishingToken(ctx context.Context, instanceURL string) (string, error) {
	if cached, ok := trustedPublishingTokens.Load(instanceURL); ok {
		return cached.(string), nil
	}
	if ctx == nil {
		ctx = context.Background()
	}
	token, err := oidc.AccessToken(ctx, os.Getenv, instanceURL)
	if errors.Is(err, oidc.ErrNoSource) {
		return "", nil
	}
	if err != nil {
		return "", err
	}
	trustedPublishingTokens.Store(instanceURL, token)
	return token, nil
}

// currentInstance returns the --context context, else an instance with the
// URL of COOLIFY_URL and no token, else the default context.
func currentInstance(cmd *cobra.Command) (*config.Instance, error) {
	contextName, _ := cmd.Flags().GetString("context")

	if instanceURL := strings.TrimRight(strings.TrimSpace(os.Getenv(URLEnv)), "/"); contextName == "" && instanceURL != "" {
		if !strings.HasPrefix(instanceURL, "http://") && !strings.HasPrefix(instanceURL, "https://") {
			return nil, fmt.Errorf("%s must start with http:// or https://", URLEnv)
		}
		return &config.Instance{Name: instanceURL, FQDN: instanceURL}, nil
	}

	cfg, err := config.Load()
	if err != nil {
		return nil, fmt.Errorf("failed to load config: %w", err)
	}

	if contextName != "" {
		instance, err := cfg.GetInstance(contextName)
		if err != nil {
			return nil, fmt.Errorf("context '%s' not found: %w", contextName, err)
		}
		return instance, nil
	}
	instance, err := cfg.GetDefault()
	if err != nil {
		return nil, fmt.Errorf("no default instance configured: %w", err)
	}
	return instance, nil
}
